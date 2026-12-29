# Decisions: reading

## D3: Navigation without a language server

**Decision.** Navigation in tiers: a parser tier that is always on, an optional precise index and
an optional live language server. When the parser is unsure, it shows a ranked list instead of
jumping.

**Status.** Accepted 2026-12-19. The parser tier, an attached SCIP index and building one for
Rust, TypeScript, JavaScript, Python, Go, Java and C# (D38) are built. Other languages and the language-server tier are not (see
[planned.md](../planned.md#precise-navigation)).

**Reason.** A language server alone needs a checkout and usually a build, warms up slowly, covers
one snapshot, and may run code from the change under review. The parser alone has no types, so
some lookups are ambiguous, and a tool that silently jumps to the wrong place would not be trusted.

**What would change it.** A larger comparison with a language server on real diffs could justify
recommending an attached index for a language that misses the
[accuracy bar](../budgets.md#navigation-accuracy-bar-proposed).

**Alternatives.** A language server only, or the parser only, for the reasons above.
Tables of framework names in the parser, considered for C# values named like their type
(`TimeSpan TimeSpan; … TimeSpan.Zero`, #479): across 12 C# trees such a value stood before a
static or enum member the parser could not tell from an instance member 109 times, against
2,982 right jumps to the value. An enum table would have fixed 84 of the 109. Rejected: a table is
data to maintain, and an attached precise index answers these.

## D15: Pointing, not a cursor

**Decision.** The mouse pointer names the target, and there is no text cursor. A selection
overrides the pointer, and single keys act on the target. Clicking a name selects its text,
in either pane. Hovering elsewhere shows documentation without changing that choice.
Click away or press Esc to return to pointing. After a jump, the arrow keys move the
target, so the viewer can be used without a mouse.

**Status.** Accepted 2026-12-19. Built except the symbols list.

**Reason.** A cursor exists so that text can be typed at it. Nothing is typed into the code here,
so a cursor would only be a second pointer to move to where the eyes already are.

**What would change it.** Nothing foreseen.

**Alternatives.** A text cursor, for the reason above. An optional Vim mode: there is no cursor
for it to drive.

## D24: Solid code, a plain header and a curated reading list

**Decision.** Nothing is inserted between lines of code: threads, drafts, questions and
annotations are markers beside their lines and open over the code. The header is plain: the
title, *Blocking* only when the review blocks, and the options, with no counters and no sign of
whether an agent is listening. The explorer shows every file. The reading list is curated and
never filled from the diff automatically.

**Status.** Accepted as built.

**Reason.** With no unlisted items or counters, the reader sees the path the agent chose, and the
explorer shows the rest.

**What would change it.** Nothing foreseen.

**Alternatives.** The daemon adding an *unlisted* item for every change the list did not cover,
counted in the header: the reader no longer sees the agent's chosen path.

## D26: A right panel that can be put away

**Decision.** A right panel and a left panel, each of which can be put away. The right panel holds
the chat with the assistant. The open item’s note has its own space at the top right.
The review's summary opens from a *Summary* button beside the options, as a box at the top right.

**Status.** From the owner 2026-12-11; a working reference, not final. The left panel, item note
and summary are built. The right panel and the chat are not.

**Reason.** The chat is also how a reading list gets written when there is none. A summary card
over the code covered the code.

**What would change it.** None recorded.

**Alternatives.** No right panel: no place for the chat. A summary card over the code: it covered
the code. Lists of threads and annotations in a panel: dropped in D24 and not brought back.

## D29: A compact comparison control that agents can set

**Decision.** Two pickers side by side, what you are at and what it is compared with, each chosen
on its own. With no comparison the second reads *None*, in a different colour from a branch name.
Each shows only a name. An agent can set both.

**Status.** Accepted as built.

**Reason.** The header that spelled the comparison out took far too much room. *None* in a branch
colour could be read as a branch called "None".

**What would change it.** None recorded.

**Alternatives.** A single merged control (`main -> sessions-to-db`): the two must be separate.
Icons: likely to confuse. A menu of kinds of comparison, each with a description: overdone.

## D30: File filters in the explorer

**Decision.** A filter panel. Include and Exclude match paths, Contains and Lacks filter by the
text in a file, and Changed only narrows a comparison to the files that differ. There is no "all"
option: everything shows until a filter is on. An agent can set the filters.

**Status.** Accepted as built.

**Reason.** None recorded.

**What would change it.** None recorded.

**Alternatives.** A switch between all files and changed files, which the panel replaced.

## D35: Documentation beside the code

**Decision.** As soon as a resolved name is underlined, show its signature, where it comes from
and a short excerpt from its declaration. It goes in the free space beside the code, aligned with
the line, or in a compact card above the code when space is tight. The source stays still.

**Status.** Accepted 2026-12-12. Built.

**Reason.** Reading often means checking several names in a row, and the reader keeps their place.
The parser already sees the declaration in the snapshot, so the text arrives with the links, with
no language server and no request on pointer movement.

**What would change it.** None recorded.

**Alternatives.** None recorded.

## D36: Go is parsed with a maintained fork of its grammar

**Decision.** Parse Go with `stefanvanburen/tree-sitter-go`, pinned by commit, instead of the
last upstream release, tree-sitter-go 0.25.0. The fork reads Go 1.26's `new(expr)` and Go 1.27's
generic methods. The pinned commit, `a3b3fb2`, is the fork's v0.25.2 tag (`cdcf601f`) plus three
commits that change only its CI workflow and test corpus, so the compiled grammar is v0.25.2's.

**Status.** Accepted 2026-12-20. Built ([#483](https://github.com/JosephWest2/review_master/issues/483)).

**Reason.** Upstream has had no release since 0.25.0, and the fixes for both forms sit in open
pull requests there. With 0.25.0, a file using either form had a parse error, and navigation
after it went wrong or was lost; in large Go projects that was a few hundred files. The fork is
the one editors such as nvim-treesitter switched to, has no external scanner, changes upstream's
Rust binding only in its metadata, and its committed parser is what its grammar generates.

**What would change it.** An upstream release that reads both forms, or the fork falling behind
the language as upstream did.

**Alternatives.** Waiting for upstream: the misreading stays. Vendoring a patched grammar: the
same result, but the repository carries a generated parser and its upkeep. Working around the
misreading in navigation: each new syntax needs its own repair, and highlighting stays wrong.

## D37: Navigation reads `Cargo.toml`

**Decision.** Rust navigation reads each package's library name and root, and the dependency
tables of the importing file's package, so that `use other_crate::Thing` jumps to the crate in
the same repository. Nothing is run, and a manifest that cannot be read leaves the answer as it
was without it.

**Status.** Accepted 2026-12-20 (option C on [#333](https://github.com/JosephWest2/review_master/issues/333)). Built.

**Reason.** The crate name in a `use` line is set by Cargo, not by directory names: a dependency
can be renamed, take its path from the workspace or have a library name of its own. On ten
workspaces most cross-crate imports gave a list before this. Each new answer was checked: its
crate against `cargo metadata`, its item against the `use` path from that crate's library root,
and by hand where that check could not place it. Reading only these fields keeps it small and needs no toolchain.

**What would change it.** An attached index or language server (D3) answering these imports.

**Alternatives.** Matching crate names to directory names: wrong for renames and `[lib] name`.
Reading the workspace's member list as well: dependencies already name the crates a file can
see. Calling `cargo metadata`: needs a toolchain and can run build code.

## D38: Indexers are fetched, builds run in the daemon

**Decision.** Each language's indexer is a release Review Master fetches itself, at the version,
URL and SHA-256 its `index.<language>` setting pins, into its data directory. Changing any
part of the release selects a separate installation. A runtime needed by the indexer is pinned and
installed with it. The project supplies its own toolchain and dependencies. The daemon runs one build at a
time with the caller's toolchain variables.
Cancelling a build or stopping the daemon ends the indexer's processes and prevents
publication of an index still being imported.

A build request finds the projects in the saved tree by their manifest and their source, at the
root and below, and runs each in its own directory. Directories are passed over by name
([the list](../using.md#precise-index-projects)), because a manifest in a test, example or
vendored tree looks like any other. Whether an outer project covers an inner one is read from
the finished outer index, since manifests do not say it reliably: Cargo, npm, pnpm and Python
workspaces each have their own rules, and the indexers do not all follow them.
Cargo is the exception, because it accepts no package below a workspace that is neither a member
nor excluded. So a member is never a project of its own, unless the finished index holds nothing of it.
For TypeScript the index also records which nested configurations the compiler used, because the
same import can name another file under another one, and a wrong jump is worse than the parser's
answer. For the same reason tests that a `tsconfig.json` excludes stay with the parser and are
counted. Pyright's `include` changes no answer, only what is checked, so scip-python also gets the
files that Git saves outside it. Not those that Git ignores: people keep generated code out that way,
and its thousands of files can take all the memory. `exclude` holds.
An index that a build made by itself for an inner project knows less of the repository, and calls code
beside the project external. So the outer index answers first. Which one does is decided for each read
and not stored, because either can be detached or built again.
Builds do not run side by side: one indexer can take several gigabytes. Those of other
repositories wait for their turn. A build that nobody asked for is cancelled for one that somebody
did.

A window may start builds by itself after one yes per repository, accepted by the owner on
2026-12-28. A build runs the project's scripts, which opening a repository to read it must not, so
the offer names them, as an editor asks whether to trust a project. The answer is a setting of the
person, `index.build`, which a repository's own file cannot give. The window makes the offer and
agents do not, so that there is one. Not chosen: a dialog, because the parser answers meanwhile,
and offering again later, because an unanswered offer is an answer too.

A build without a caller has less than one from a shell, so it never replaces a current index, and it
uses what the last index was built with. In Go it stays offline, because the person's settings that keep
the names of private modules from a public server can be missing. That was decided in the review of
[#1140](https://github.com/JosephWest2/review_master/pull/1140) and the owner may overrule it.

A Java index comes from the project's own Maven or Gradle build. That build writes into the
checkout, and scip-java needs it to start from nothing, which would delete the person's compiled
classes. Maven has no option to put `target/` elsewhere. So the build runs in a private copy of
the files its index is checked against, removed at the end, and a generated source in the copy is
left out of the index without stopping the rest. The copy borrows the Git objects, because
version plugins fail without a history. C# builds share the copy, because a restore writes `obj/`
and a target can write anywhere.

scip-dotnet ends with success when MSBuild could not load a project, so its output is read for that
and becomes a warning, or the failure if nothing was indexed. Review Master runs `dotnet restore`
itself, because the one in scip-dotnet fails at a space in a path and says nothing. Where scip-dotnet
is known to name the wrong overload, its answer is dropped for the parser's list.

The path command and viewer tools report navigation for the displayed snapshot when a
project opens. The caller checks for the toolchain in the same places a build would.
Opening a window needs no build or paired browser to report this. The default guidance says
navigation is approximate and how to build an index, and leaves the choice to the person, who
answers the window's offer or can make it once in their [standing instructions](../agents.md#rules-across-tools). In blind runs,
agents told only to open a project did not build even when the guidance asked them to.

Before starting the indexer, capture the working tree, and hash ignored sources and configuration
for the language under the repository root. Check the saved sources, manifests, locks and every
exported document against the end of the build. If an input differs or a document has no starting
identity, discard the whole export and report that the agent should build again. The commit is not
compared, because agents commit what they are indexing and that leaves the files alone. For Rust,
new files other than source, manifests and settings of Cargo or the toolchain are allowed, and so is
a new `Cargo.lock`. A Rust package that Git ignores, such as one in an agent's worktree, is left out
only if Cargo is known not to read it. Following paths in the manifests missed other ways to reach
one, so Cargo is asked, and in every unclear case the manifests are compared. Attach to the final
snapshot, checking it again after import.

Compare file metadata too for paths in the starting snapshot, so a checkout and return that
rewrites a file invalidates the export. Ignored sources use content alone because build
scripts can rewrite identical generated code on every run.
Rust code from build scripts can change until rust-analyzer has run them, because the first run
writes it. A change after that discards the export: the code was loaded by then. A new output
directory is taken for another build's, such as one for release, only if the package still has
an older one. One case is missed: the script first runs during the index build, `cargo clean`
then removes that output, and an older output of the package remains or none is there at the end.
Keep hashes for inputs outside that snapshot with the attachment, including an ignored lock
created beside a manifest and the Rust code build scripts generated, which the export leaves
out. Recheck them before reuse. On navigation, check exported files, Cargo metadata and that
generated code. Reading an entire dependency tree on every hover would
put its cost on the reader.
A prebuilt or older attachment without this evidence can still be read, but a build request
builds afresh.

An index answers for each snapshot with the tree it was built for, whatever the commit, because
names depend on the code and not on its history. Uses in several projects built here are joined
without regard to the commit that scip-go and scip-python write into a symbol. Its file name still
holds the commit it was built on, for the clean-up.

A definition is taken from another index only on proof that it is the one meant, because two packages
can have the same name and version, and a wrong jump is worse than a list. An equal name is no proof
([#656](https://github.com/JosephWest2/review_master/issues/656)). Two things are. When a second index holds the same file, it was built from the same
packages, and answers at the places where the first knows nothing or only that a name comes from
elsewhere. The index that answers at a place also lists it as a use, so that none is lost or there
twice. For Go, `go.mod` and `go.work` say which directory a module path stands for.
Otherwise the parser answers for the packages that are certain to be saved here, without the places
that the index rules out, and only of them the reader is told "No definition". For Rust these are the
packages that the index holds code of, and those that `Cargo.toml` reads by path. scip-python gives
names of installed packages the project's own name, so for Python nothing is certain.

An agent that edits and builds would leave one index for each state of the working tree, so a build
[removes those nobody can expect](../using.md#pointing-and-navigating). A file goes only on proof
that it is no commit's: its name matches a commit in the checkout's reflog, and no commit there has
its tree. In doubt it counts as a commit's, and the last few of those stay. The limit is a number of
commits, because that is easier to say than a size. What is in a review, has a comment or is in an open
window is never removed and does not count. An open window saves a snapshot for each change it notices.
One of an uncommitted state counts as in use for a day after a page last read it. One of a commit does
not: whoever follows an agent's commits reads each of them, and all would stay.

A definition whose name is not the text at its place is how an index of other source shows, so
the import leaves that file to the parser. In an index built here the sources were compared, and
only that name goes to the parser. For an index attached by hand, the evidence has to be in the
index: it names the macro used at that place and where the macro's `#define` is, and the snapshot
has the same word in both. The place is then one choice in a list, never a jump, because dropping
it could make the one definition left look like the only one. This does not cover the macro's body,
its arguments or the rest of the file, so an index of other source can still give a wrong jump there.
File times and the project path in an index are no evidence, since both survive a checkout of other
source.
A C or C++ name that is also defined outside the repository is a list even with one definition here, also
where a library is compiled against an installed copy of itself: the index does not say which one a use
means. Only the namespace `std` is external.

A precise answer wins. Where the index has nothing, or only a symbol that is known to be
uncertain, the reader gets what the parser alone would give, with its badge. A list of uses that is
known to lack some says so.

Two kinds of Python symbols are uncertain. scip-python writes `from . import types` as the standard
library's `types`, so a module name could be another module of the project. And it takes the first
declaration of a name that an import and another one share, such as `DEBUG` in settings that begin
with `from .base import *`, where the last one that ran counts.

Faults of a pinned indexer that could only be guessed at here are mended as it loads (`python.cjs`,
`configs.cjs`), because it knows the types. A build warns when `python.cjs` no longer
fits. Check `configs.cjs` when its pin moves.

**Status.** Proposed; built for Rust, TypeScript, JavaScript, Python and Go ([#491](https://github.com/JosephWest2/review_master/issues/491)) and Java and C# ([#664](https://github.com/JosephWest2/review_master/issues/664)).

**Reason.** A pinned binary behaves the same on every machine and needs nothing from the person's
toolchain, which Review Master never changes. The working tree is what the indexer can read
without a second checkout and build. In the first trial `cargo metadata` created `Cargo.lock`.
A changed import can redirect a name in an untouched file, even when the file containing
the import is ignored by Git. The daemon's environment is kept short,
so the caller sends where its toolchain lives. A build that outlived the daemon would have
nobody bounding it.

**Alternatives.** Reading workspace members from each manifest format: four parsers, and still
only a guess at what the indexer does. One index merged from all projects: a change in one would
rebuild the others, and one failure would cost them all. For old indexes: keeping only the newest few
would remove those of open reviews; keeping every saved snapshot would remove nothing while a window
is open; keeping those of all commits took 1 GB in two hours beside an agent (#1078).

**What would change it.** An indexer the toolchain ships that release binaries cannot match, or
measurements showing reviews need indexes of commits other than the one checked out.

**Alternatives.** The rustup `rust-analyzer` component: its version follows the toolchain, it may
be absent, and adding it changes the person's toolchain. Building at a commit in a temporary
checkout: a second full build of every dependency for each commit. Several builds at once: each
can take gigabytes.

## D41: A second pane instead of Peek

**Decision.** The code view is there twice, as a main pane and a second one. `v` opens in the second
and `g` in the main one, wherever the name is. The second pane stays until the person closes it, has a
history of its own, and shows one side of a file in the version of the main pane. The keys act in the
pane that the pointer last moved in or the wheel last turned in.

**Status.** From the owner 2026-12-28 ([#133](https://github.com/JosephWest2/review_master/issues/133)). Built.

**Reason.** Who explores code keeps one place as a reference while the other moves. A card that
closed with the next jump could not be that. Both panes use one renderer, because Peek's own had to be
given wrapping, cards, lists, selection and comments one by one, and each differed a little.

**What would change it.** Wish for a third place, or for tabs in one.

**Alternatives.** Keeping Peek and letting it stay: a second renderer to keep equal. A selected name
that keeps the keys across panes, as with Peek: after a click in the code, `v` on a name in the second
pane would open the clicked one again. Layouts in the second pane: a definition has one side.
