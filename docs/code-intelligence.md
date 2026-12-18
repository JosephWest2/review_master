# Code intelligence

This document covers how the daemon reads code, computes diffs, highlights syntax and answers
"where is this defined?" without a checkout, a build or a language server.

## The problem with the usual approach

In an editor, go-to-definition comes from a language server. A language server needs the files on
disk, usually needs the project to build, and analyses one version of the code at a time. To
navigate a diff you would have to check out the head commit in a working tree, install dependencies,
wait for the server to index, and still have nothing for the base side. That is slow and it is a lot
of setup for a review.

Viewing has a property that editing does not: the code you are looking at is a fixed snapshot. A
commit never changes, and even a working tree is, at any moment, a set of files with known contents.
That makes a different approach possible.

## Snapshots and comparisons

Two ideas carry everything in this document, and the second is optional.

A **snapshot** is the code at one point: a map from each path to the contents of that file. It can
be:

- **a commit**, named by any git revision;
- **a working tree**, as the files are on disk right now. The daemon reuses clean index entries,
  hashes changed content within the reader limits and follows changes on disk. It writes
  nothing to the repository to do this. The directory does not have to be in a git
  repository. Ignore files are honoured where they exist. A plain directory opens as a
  working snapshot. The comparison pickers require a Git repository.

A working tree changes, so it is handled as a series of fixed states. Each state is identified by
its contents, and everything said about a snapshot (a location, a go-to-definition answer, a
handle the assistant holds) is about one state. When files change on disk the daemon makes the
next state. Files you are not looking at update quietly. The file you have open does not change
under you: a notice says it changed on disk, and you switch when you choose. A location from an
earlier state is carried forward by its quoted text, as a thread's anchor is, and is shown as
moved or gone if the text is no longer there.

While the viewer is visible it requests a fresh capture every 2.5 seconds for live sides,
pausing during dialogs and while a reload is pending. A submitted working tree stays
fixed. Each search uses the saved bytes for one comparison. Search results reopen that
state. All-files search and Contains share a batched text reader. File search reuses the
viewer’s cached rows, so typing does not recompute the diff.

Highlighting, outlines, the explorer, search, go-to-definition, references and the assistant all
work on a snapshot. None of them needs anything else.

A **comparison** is a second snapshot to compare the first against. It adds a diff on top: changed
files are marked in the explorer, and added and removed lines are shown in the viewer. With no
comparison there is simply no diff, and everything else is the same.

So a diff is a layer, not a mode, and the two-commit review is one use of the viewer, not its
definition:

| What you are doing | Snapshot | Compared with |
| --- | --- | --- |
| Looking around a code base | Any commit, or the working tree | Nothing |
| Seeing what is uncommitted | The working tree | `HEAD` |
| Reading a commit | That commit | Its parent |
| Reviewing an agent's change | The review's head | The review's base |
| Seeing what an agent changed since you last looked | The newest revision's head | The previous revision's head |
| Reading code an agent asks you to look at, with no change involved | The commit it names | Nothing |

The daemon, the index, the viewer and the assistant are built on the snapshot. Nothing in them may
assume that a comparison exists.

### Search measurements

A release build opened disposable working trees in headless Chromium. After the tree and
first file loaded, timing ran from the input event through two animation frames after the
first visible result, or after all matches were marked for file search.

| Working tree | Query | Time | Budget |
| --- | --- | ---: | ---: |
| Git `effcdde3`, 4,879 files | `include` | 91 ms | 200 ms |
| Rust 1.82 `f6e511ee`, 49,312 files | `use` followed by a space | 92 ms | 200 ms |
| One 20,000-line text file, one hit per line | `screen` | 33 ms | 50 ms |

Over loopback, three runs returned the first batch in 20–22 ms on Git and 43–48 ms on
Rust. A separate Contains query with no matches read to the end in 223 ms and 733 ms
respectively, skipping 35 and 52 entries under the text reader limits. These full scans
have no early result to display.

## Reading git without a checkout

The daemon opens the repository's object database and reads file contents by id.
A repository list or a standalone anchor checks paths and reads at most the named files,
without saving a snapshot. In a bare repository it uses `HEAD`.

### Reader limits (proposed)

The numbers here are defaults. `rvw config search git` lists the adjustable time,
capture, comparison and rename budgets. Buffer and object-format ceilings still apply.

The reader uses gitoxide for commit and tree decoding, hashing, tree encoding and histogram
diffs. It requires **Git 2.36 or later** for repository access. That baseline understands
`core.fsmonitor=false` as a boolean. Git resolves revisions and merge bases, reads the index,
attributes, ignore rules and raw objects, and updates pin refs. Each operation has eight
seconds. On timeout the reader kills the entire process group, including during pack
decompression. Git runs with a clean environment, without optional locks, a pager, prompts,
hooks, a filesystem monitor or replacement objects. All transports are forbidden, even for
promisor remotes. Git 2.45 and newer also receive `--no-lazy-fetch`.

A working snapshot starts with the index, including staged blobs, sparse entries and
submodule commit ids. The reader checks cached file metadata without refreshing the index.
One Git process lists tracked and untracked paths against the same index. If the index
changes during listing, the reader keeps the paths and verifies working content instead
of relying on index timestamps. A query outside the repository supplies the user's
`core.excludesFile` or the default Git ignore file in the user's configuration directory.
A plain directory uses an empty temporary index outside the source for ignore rules.
Each directory is opened relative to its parent without following links. A link contributes its link text. A missing tracked path counts
as deleted unless it is outside the sparse checkout. An unmerged index is refused.

A metadata change alone does not mean the file changed. The reader hashes tracked files
in fixed-size chunks whenever their metadata needs checking, even above the storage limit.
It keeps verified ids in a replaceable cache in the daemon's store, keyed by checkout, path,
file metadata, index id and conversion rules. The reader trusts metadata only when both
file timestamps predate the start of capture by more than two seconds. This covers a
same-size edit in the same filesystem tick. The timestamps must also predate the index
or the capture that verified the bytes. The daemon store's clock plays no part in this
decision. A timeout fails the capture but saves completed verifications for the next
attempt. When a checkout first creates a cache, the store removes caches for missing
roots and those idle for more than 30 days.

If a file changes during verification, the reader retries that file once. If it changes
again, the reader takes one copy bounded by its observed length and uses that copy for
conversion, hashing and storage. The usual storage limits apply. The file gets a
`Changing` notice and stays out of the cache. The result gives the count and up to 32
affected paths.

A capture can store up to 128 MiB of distinct working content, 16 MiB per tracked or plain
file and 1 MiB per untracked file. Checking a file costs none of that allowance. A file
that does not fit stays present with its mode, size and a `Large` notice. A verified hash
can still establish equality with another version. Two unknown hashes cannot.

Only the first 1,000 eligible untracked paths are included. The reader counts the remaining
names as Git emits them, without retaining the listing. Nested repositories and worktrees
are skipped. The omission report gives the count and the first 32 paths. Names must be
relative UTF-8 paths of at most 4,096 bytes without empty, dot, parent or Git metadata
components. Invalid entries are skipped individually and reported with replacement
characters for undecodable bytes. Backslashes are ordinary characters on Unix.

The snapshot limit is 100,000 entries. Buffered Git output and manifest reads have a separate
128 MiB aggregate budget, with at most 32 MiB per buffered listing or manifest and 16 MiB per
decoded tree or commit. These limits and timeouts can still stop an operation.

A working revision records the checkout's `HEAD` at capture time. The daemon reuses blobs
from that commit's tree. It saves other captured content, including staged blobs, sparse
index entries and intent-to-add files, with the manifest in its own `SnapshotStore`.
A plain directory or unborn branch has no checkout commit, so all captured bytes go into
the store. The store publishes complete objects by atomic rename. A later capture
replaces a corrupt copy when it encounters the same content. Reclaiming unreachable
daemon objects is still open.

After the review transaction commits, the daemon pins that checkout commit along with the
revision's other commits. It writes no uncommitted content to Git. A failed pin is visible
as `pin_failed` while retries are pending. If Git pruned the commit between capture and
pinning, the daemon pins the commits still available and reports the missing ones.
A missing commit, repository or linked worktree registration produces `pin_abandoned`
and stops retries.
When an older revision has lost content, a new revision keeps the affected items unread
and marks ranges it cannot map as missing. A thread without a recoverable anchor stays
on its original revision.

The explorer compares path, mode and content id first. Exact renames need no file reads.
For remaining candidates it compares common byte spans at a 50% threshold, up to 1,024
pairs and 8 MiB of candidates. Beyond that it reports the limit and keeps additions and
deletions separate. No line diffs are needed to list changed paths. With no comparison
there is no changed-path list. A pair of identical snapshots gives an empty one.

### Content ids

A commit points to a tree, which maps each path to a blob id. A blob id is a hash of the file's
contents. Two consequences follow:

- **A snapshot is just a map from path to blob id.** Listing every file at a commit is cheap and
  needs no file contents.
- **Anything derived from one blob alone can be cached under its id.** Tokens, symbols and scopes
  for a file version are computed once. Base and head usually share almost all of their blobs, and
  so do successive revisions of a review, so most lookups find the work already done. The cache key
  is the blob id, the language the file was taken to be, and the versions of the grammar and the
  queries. The language is part of the key because the same bytes at two paths can be two
  languages, and one blob can appear at several paths in a snapshot. An upgrade recomputes. The
  cache has a size limit and evicts what was used least recently, sparing blobs that open reviews
  refer to.
- **What depends on other files is computed per snapshot.** Resolving an import depends on where
  the file sits and on project files such as `Cargo.toml`, `tsconfig.json` or `go.mod` at that
  commit. That resolution is a thin layer over the per-blob data, kept per snapshot and per path,
  and it is cheap because it reads only the cached records. A diff is kept under both file
  versions and the options it was made with. Answers worked out while the background index is
  still filling are marked as provisional and worked out again when it finishes.

```mermaid
flowchart LR
    subgraph submit["On submit"]
        direction TB
        t1["Resolve base and head to commits"] --> t2["Diff the two trees<br/>with rename detection"]
        t2 --> t3["Diff each changed blob pair<br/>lines, then words within lines"]
        t2 --> t4["Parse changed blobs<br/>both sides"]
        t4 --> t5["Tokens, symbols, scopes, imports<br/>cached by blob id"]
    end
    subgraph background["In the background"]
        direction TB
        b1["Parse files the changed files import"] --> b2["Parse the rest of the head snapshot"]
        b2 --> b3["Name index complete"]
    end
    t5 --> b1
```

This diagram shows the intended indexing pipeline. Today the daemon prepares a file
when the [viewer](viewer-api.md) first requests it, including a prefetch. In the planned
pipeline the changed files are ready when `submit_review` returns. The rest of the snapshot is indexed in the
background, nearest files first. Navigation works at once and gets more complete over the next
seconds. The UI shows when indexing is still running.

## Diff

A diff is computed when a snapshot has a comparison, and only then.
The reader supplies file status and line rows today. Word marks, whitespace controls and
automatic collapsing belong to later viewer work.

- **Files.** A tree-to-tree diff with rename detection gives the list of added, removed, modified
  and renamed files.
- **Lines.** Each changed pair of blobs is diffed with the histogram algorithm, which gives readable
  hunks for code.
- **Words.** Inside a changed line, a second pass marks the words that changed.
- **Noise.** Whitespace-only changes can be hidden with a toggle. Generated files, lock files and
  binaries are detected (by `.gitattributes`, by name and by content) and collapsed by default.

The daemon turns this into **rows** for the viewer. A row is a context line, an added line or a
removed line, with its line number on each side. With no comparison, every row is a plain line of
the file, and the same viewer draws it. With a comparison, the default view is the whole file with
removed lines interleaved. "Changes only" filters the same rows to hunks with context. Split view
pairs the same rows into two columns. One row model serves all three views, so switching between
them is instant.

Later: detecting moved blocks, so that code that moved without changing is shown as a move and not
as a deletion plus an addition.

## Syntax highlighting

The daemon parses each blob with tree-sitter and runs the grammar's highlight query. The result is a
compact list of tokens per line, cached by blob id and grammar version. The client applies the
tokens as it draws rows. It never parses.

The daemon ships grammars for the ten proposed first-class languages, JSX and TSX,
Markdown blocks, JSON, TOML, YAML, HTML, CSS and shell. It uses the filename or
extension first and then checks the first line for an interpreter or PHP opening tag.
The current parser ceiling is 1 MiB and 16 KiB per line. Parsing and querying share a
500 ms deadline per side and an 8 MiB ceiling on cumulative capture lengths. Exceeding
a limit gives plain text and an explicit reason. These limits leave the Git reader's
larger line comparison limits intact.

JavaScript and TypeScript, including JSX and TSX, use the query's `#is-not? local`
checks for built-ins. On the first such match the highlighter walks the same tree
under the same deadline. Imports, parameters and declarations keep the ordinary
token class for that name throughout their scope, including before a declaration.
A method's parameters cover its defaults and body. Its computed name uses the
surrounding scope. Default values are expressions. `using` and `await using` bind
names in the enclosing block. Names in an `export … from` clause belong to the
other module and introduce no local bindings.

This check uses syntax alone. The highlighter skips guarded built-ins inside a
`with` body, in a scope with an escaped binding name, or throughout a parse with
errors. Each Markdown fence has its own scope.

An in-memory LRU holds up to 4 MiB of styles by blob id, language and query version.
The grammar version is fixed for the life of the process. A second LRU holds up to
10 MiB of file rows and styles by the saved manifests, path and reader budgets. Neither
holds more than 64 entries. Up to two viewer requests prepare data at once. A large
diff can parse the two versions concurrently.

The same parse tree also yields:

- **Folding ranges**, used to collapse unchanged functions.
- **An outline** of the file. The UI shows it as the [symbols list](ui.md#finding-things).
- **A changed-symbol outline.** Both sides are parsed, so the daemon can say which functions, types
  and methods a change touched. The UI shows this per file, and agents can point an item at a symbol
  instead of at line numbers.

A file in a language with no grammar is shown as plain text.

## Markdown

Markdown is everywhere in this tool's work: the READMEs and design documents in the repositories
you read, and the summaries, notes, comments and answers that agents write. So a Markdown parser is
built in, and Markdown is shown rendered: headings, lists, tables, task lists, links, images and
code blocks, laid out to be read.

The daemon parses Markdown with `pulldown-cmark`, including tables, strikethrough
and task lists. The client draws the same events in files and review text.

- **Every rendered block knows its source lines.** The parser records where each heading,
  paragraph, list item and table row came from. That is what lets you point at a rendered
  paragraph and comment on it or ask about it: the target is the block, and the anchor is its
  lines in the file.
- **Code blocks are highlighted** by the same grammars as code files. Fence names
  are case insensitive. Both `C` and `c` mean C. The uppercase `.C` and `.H`
  convention for C++ applies only to filenames.
- **Links go somewhere useful.** A relative link to a file in the repository opens it in the
  viewer, at the same snapshot. A link to a heading scrolls to it. A link out of the repository
  shows where it goes and opens in the browser.
- **Images in the repository are shown**, read from the snapshot like any other file. Remote
  images are not loaded. They appear as links.
- **The headings are the file's symbols**, so the symbols list is its table of contents.
- **Diagrams.** A fence named `mermaid` draws a diagram. The client loads the
  bundled Mermaid library when a diagram approaches the visible area. One
  sandboxed frame processes them in turn and stops after 30 seconds of inactivity.
  The frame has no network access. Only pixels, dimensions and an accessible
  description pass back to the reader. Diagram links are inert.
  User journeys use SVG text for task and section labels. Actor names stay
  on one line. When a task or section has more than two explicit lines, the
  renderer joins them with spaces so they fit in the box.
  A failed render leaves the source in place. The same applies beyond 16,384
  UTF-16 code units, 256 graph edges, 8,192 pixels on either axis or eight million
  pixels at natural size. The reader allows up to five seconds to load the
  local library, then up to five seconds to draw each block.
- **Embedded HTML is not run.** A file in a repository is untrusted. A few harmless tags that
  READMEs commonly use are kept (line breaks, `details`, keyboard keys, images from the
  repository). Everything else is shown as text. Scripts, styles and frames never reach the page.

The [restricted renderer](viewer-api.md#markdown) for saved files and agent text uses pulldown-cmark.
It discards HTML, uses only image descriptions and provides link destinations as
inert text. Richer repository links and embedded images are later work.

How it looks in the viewer is in [ui.md](ui.md#markdown).

## Go to definition, in tiers

The MVP uses [tier 0](#tier-0-the-parser) on both sides of a comparison. The
diagram includes two proposed ways to refine an answer. A precise index and a
live language server are future work. Most of the lookup happens before a
keypress. See [what is computed when](#what-is-computed-when).

```mermaid
flowchart TB
    click1["You invoke go-to-definition on a name"] --> q1{"Precise index or language server<br/>covers this file?"}
    q1 -->|"yes"| p1["Use it<br/>result marked precise"]
    q1 -->|"no"| m1{"Used as a member, like x.name,<br/>with a receiver of unknown type?"}
    m1 -->|"yes"| s5
    m1 -->|"no"| s1{"Bound in an enclosing scope<br/>in this file?"}
    s1 -->|"yes"| r1["Jump<br/>marked scoped"]
    s1 -->|"no"| s2{"Defined at the top level<br/>of this file?"}
    s2 -->|"yes"| r1
    s2 -->|"no"| named{"Explicit type import binds this<br/>simple name in Java or PHP?"}
    named -->|"yes"| s4
    named -->|"no"| s3{"Defined in the same package<br/>or module?"}
    s3 -->|"yes"| r2["Jump to the definition"]
    s3 -->|"no"| s4{"Imported?<br/>Resolve the import to a file<br/>in the snapshot"}
    s4 -->|"resolved"| r2
    s4 -->|"points outside the repository"| r5["Say it is defined outside<br/>show the import"]
    s4 -->|"no import or unresolved"| s5["Look the name up in the whole snapshot<br/>filter by language and kind, rank by proximity"]
    s5 --> r3["Show a ranked list<br/>never jump on a guess"]
```

### What is computed when

Go-to-definition has to feel instant, so the work is moved ahead of the request in three stages.

| When | What is done | Cost |
| --- | --- | --- |
| **Indexing**, in the background, once per file version | Parsing. Extracting definitions, scopes, imports and type relations. Adding names to the name index. | The expensive part. Cached by content id and never repeated. |
| **When a file is served to the viewer** | Every identifier in that file is resolved through the steps in the diagram. The answers follow the file's tokens in the same response, so they never hold up the first paint. For a name matched by name alone, what is sent is that fact and not the candidates. | A few lookups per identifier in data that is already in memory. Done for the open file, and ahead of time for the next item in the reading list. |
| **When you press the key** | The client reads the answer it already has and navigates. | No request to the daemon, except for a name-only match, whose list of candidates is one lookup. |

So the decision steps in the diagram do run per identifier, but they run when the file is loaded,
not when you ask, and each step is a lookup in a table that indexing already built. Nothing is
parsed or searched at that point.

Two cases still go to the daemon when you ask, and each is a single lookup with a budget of
50 ms:

- **A file whose answers are not ready yet**, for example one opened a moment ago in a large
  repository.
- **A name matched by name alone.** The file's answers record that it is a name-only match. The
  list of candidates is fetched when you ask, which also means it is current while the
  background index is still filling.

Having the answers in the client is what makes pointing work. There is no text cursor: the code
under the mouse pointer is what a key acts on ([ui.md](ui.md#pointing-not-a-cursor)). As the
pointer moves, a name that resolves is underlined, so you see what can be followed before you ask,
and its signature and documentation appear without a request.

A precise index or a language server, when one is in use, feeds the same per-file answers. A live
language server is the exception: it answers when asked, and its speed is its own.

### Tier 0: the parser

The [viewer API](viewer-api.md#opening-a-file-with-navigation) starts the head index on the
first tree or file request. A file or navigation request with a comparison also schedules
the base. Each side has its own names and paths. They share parsed facts by content id and
grammar, including when an unchanged file moves. Opening a file can race the index. The
viewer receives rows first and can use partial links while the index fills.
This applies to a review, an exploration and a custom comparison in either one.
The viewer paints the first page before decoding the link record. Opening the
next prefetched item reuses that record. The open file refreshes pending links
from the beginning and appends continuation pages once the index settles.
Pointer movement and signature display use the loaded spans. Following a ready
jump needs no resolution request. Reading a destination outside the row cache
can still require a file request.

The resolver can attach an [offline reference](offline-reference.md) to an
outside answer for a known built-in, Rust’s `chars().count()` chain or a
supported Python import.
The viewer uses the key for that side to show a versioned card without a
request. A reference never supplies a snapshot location.

A resolved link can show text from the declaration in that side’s snapshot.
The parser takes the nearest group of leading line comments or one leading
block comment, including JSDoc. It follows exports and templates and looks
back at most 64 syntax siblings. A blank line, intervening code or a trailing
comment ends the search, even between decorators or attributes. A comment
below a decorator or C++ attribute takes precedence over one above it,
including inside a template.

- In JavaScript and TypeScript, a comment above a `const`, `let` or `var`
  statement describes the first variable. Each later variable can have
  its own leading comment after the comma.
- In C and C++, a closer comment between declaration specifiers or
  between the type and a name takes precedence. This includes gaps
  in `unsigned long`, around qualifiers, inside a pointer or reference
  declaration and before a function definition’s name. A blank line
  there breaks attachment.
  Names on the same line as the first name, as in `int x, y;`, share the
  leading comment. A name on a later line after a comma uses only its
  own leading comment, including for fields and function prototypes.
  A `typedef` can share its description across a wrapped list of aliases
  until a comment or blank line separates them. An interruption inside
  a middle alias also ends sharing. Comments inside parameter lists,
  array sizes or initializers stay with those parts of the declaration.
- Each member of a Go `const`, `var` or `type` group gets only its own
  leading comments. The group description belongs to the group.
- Python comments must line up with the declaration, including comments
  before the first method or nested definition and its decorators.
  Functions and classes prefer a single plain or raw string as their first statement.
- C and C++ accept Doxygen `//!` and `/*!`. In Rust these describe the
  enclosing scope. Rust combines `///` lines, `/** ... */` blocks and literal
  `#[doc = "..."]` attributes in source order across attributes and implementation
  notes, including ordinary line or block comments with SPDX or generator
  notices. These notices end an ordinary comment group. The attribute
  can also use a raw string such as `#[doc = r#"Reads."#]`
  with any matching number of hashes. The parser never evaluates macros.
  When no explicit docs are present, it uses the nearest ordinary line group or block.

The parser recognizes common copyright and license notices, SPDX lines,
Python encoding declarations in the first two lines and JSDoc `@module`
blocks. It skips continuation lines in common multiline licenses such as
Apache, MIT, GPL and the Chromium BSD notice. It recognizes a copyright
year below a title in an ordinary block and license banners starting with `/*!` in
JavaScript and TypeScript. A banner can include a copyright year such as
`©2026`, a separate attribution field such as `| (c) Contributors`, or a
product version followed by a license name or identifier such as `MIT` or
`Apache-2.0`. Pipes and line breaks both separate banner fields, including
statements such as `Licensed under MIT`. A short
license statement such as “Distributed under the MIT License.” ends the
notice. The description immediately below it still counts. For longer
terms, a separate doc comment, an empty comment line or a recognized
closing line separates the description. Comments describing what
`Copyright` or `License` does still count.

Generated-file notices and standalone “Do not edit” warnings end an ordinary
comment group. A generator can name its input on the line immediately
below its notice. A label such as `source: bill.proto` there goes with
the notice. On its own, the same comment stays with the declaration.
An ordinary “Generated by …” credit counts as a notice too.
In explicit documentation, “Generated by the invoice builder” describes
the declaration with or without a final period. A statement that the file
itself was generated (“This is a generated file”), an `@generated` tag or
an accompanying “Do not edit” warning marks a notice. “Generated file” and
“Generated code” count as notices on their own or with a generator credit.
Descriptions such as “Generated file names include the order ID” and
“Generated code uses this helper” stay with the surrounding documentation.
In C#, an `<auto-generated>` or `<autogenerated>` header ends at its
closing or self-closing tag and any adjoining separator lines. A description
between that header and the declaration still appears.

Directives follow the language of the file. Go skips `//go:noinline`,
`//line tax.go:20` and `//nolint:errcheck` so the description above them
survives. Python skips `# type: ignore`, `# fmt: off`, `# fmt: on`, `# ruff: noqa`
and `# mypy: ignore-errors` but keeps descriptions starting with `Type:`.
It also skips rule lists such as `# ruff: noqa: F401` and
`# pylint: disable=missing-function-docstring`.
JavaScript and TypeScript skip line and block directives such as
`// prettier-ignore`, `/* eslint-disable-next-line */`, `/* istanbul ignore next */`
and `/* c8 ignore next */` between the description and declaration.
They also recognize standalone file pragmas
such as `@format`, `@flow strict` and `@jsxImportSource preact`.
TypeScript and TSX also skip triple-slash
`reference`, `amd-module` and `amd-dependency` directives. A reference can
put `preserve` or `resolution-mode` before or after its target.
The viewer shows source spelling, including escapes. The index keeps a plain
excerpt with whitespace collapsed for lookups. When the layout differs it
also keeps line breaks, one blank line between paragraphs and indentation
inside examples for the reader. It removes the comment margin and common
indentation on Python docstring continuation lines. In a block comment,
the reader removes a leading star when every nonblank continuation line
has a separate star at the start. Without that margin, an example such
as `*p = 0;` keeps its operator. Each spelling is limited to 320 Unicode
scalars, plus an ellipsis when shortened. The navigation page carries
just the reader spelling, shared across uses. Empty text leaves the
signature and provenance alone.

The signature is the trimmed source line containing the name. For lines over
320 bytes the index keeps the first 160 scalars. The viewer recognizes common
declaration tokens locally using the language or the definition path.
This is a short fragment, so the coloring can differ from the parser’s
full-file highlighting. Unknown languages use plain text.

One background worker reads regular files in batches of up to 1,024 paths or 4 MiB.
Up to four parsers run at once. Each file has the highlighting size and line limits, a
500 ms deadline, a depth limit of 256, and limits of 100,000 names and 1,024 imports.
An identifier can use up to 512 bytes. The index stops at an estimated 1 GiB per side.
Two recent comparisons can stay in memory. Idle entries expire after about a minute.
A partial index marks its answers incomplete and keeps package and import candidates in
lists where missing files might change a jump. Source files identified by their path
count as skipped if capture or reader limits prevent access or they exceed 1 MiB.
Files identified as source by their path or a readable first line also count as
skipped if they contain NUL bytes or invalid UTF-8. An unseen overload in another
file can change the answer.

On Linux with glibc, the daemon sets a 1 MiB heap trim threshold at startup. This
keeps large index allocations from raising the threshold and leaving free pages
resident after eviction. The release test `navigation_idle_memory` measures daemon
RSS after 75 seconds of inactivity and checks that navigation rebuilds on demand.

For each blob the daemon extracts, with tree-sitter queries:

- **definitions**: name, kind (function, method, type, constant, module, field), range, enclosing
  container, and the signature line;
- **scopes and local bindings**: parameters, local variables, and where each is visible;
- **imports**: which names come from which module path;
- **type relations**: which types implement, extend or inherit from which (an `impl Trait for
  Type`, a class that `implements` or `extends`);
- **references**: identifier occurrences, with a syntactic role where the grammar gives one (call,
  type position, field access).

Resolution follows the steps in the diagram. For a simple type name, a Java single-type
import or a PHP class `use` (including an alias) takes precedence over another file in
the same package or namespace. The resolver goes straight from step 2 to step 4 for
that binding. If the target is missing, it cannot substitute a sibling or a wildcard
match. Java package wildcards still come after the same package.

1. **Local binding.** The name is a parameter or local variable in an enclosing scope. The result
   is marked *scoped*. It is right in the great majority of cases, and wrong where a language's
   scoping is subtler than its syntax shows (hoisting, Python's function-wide scopes, names
   introduced by macros).
2. **Same file.** The name is defined at the top level of the file.
3. **Same package or module.** In languages where files in one package see each other's names with
   no import (Go, Java, Kotlin, C#, Swift), the name is looked up in the file's package.
4. **Import.** The file imports the name. A per-language resolver maps the module path to a file in
   the snapshot (Rust's module tree and `use` paths, TypeScript's relative imports and path aliases,
   Python packages, Go package directories, Java packages, C and C++ includes, C# namespaces and
   `using` directives, PHP namespaces and `use` statements) and finds the definition there. If the
   import points outside the repository, the answer is "defined outside this repository", with the
   import shown. That is a correct answer, not a failure.
5. **Name lookup.** The name is looked up across the whole snapshot. Candidates are filtered by
   language and by kind (a call wants a function or method, a type position wants a type) and ranked
   by proximity: same directory, same package or crate, files in the diff.

**When it jumps and when it lists.** Steps 1 to 4 can jump, because each rests on something the
code says. Step 5 is a guess from the name alone, so it always shows a list, even when the list has
one entry. While background indexing is still running, a lookup that reaches step 5 says the list
may be incomplete.

**Member access is the exception.** In `x.get()`, the name `get` belongs to whatever type `x` has,
and the parser does not know that type. A function called `get` in the same file or package is not
evidence, and neither is a local variable of that name. So a name used as a member skips steps 1
to 4 and goes to the ranked list, unless the
receiver is `self` or `this` inside a type, or a type hint identifies the receiver's type. Without
this rule, `x.get()` on a library type would jump confidently to an unrelated `get`.

**More than one answer means a list.** *(Proposed.)* Steps 1 to 4 jump only when the code gives
exactly one answer. Where it gives several, the result is a list, as in step 5: overloads of one
name, a name shadowed in a way the syntax does not settle, an alias, a type declared in parts
across files (C#'s partial types), a definition that exists under more than one build condition
(`#ifdef`, `cfg`), and a name re-exported from more than one place.

In Java and C++, a catch parameter belongs to its own handler. A Java resource
declared in a `try` header is visible to later resources and the try body. Its
scope ends before any `catch` or `finally` clause. A Java variable declared
directly under a switch label stays in scope through the rest of the switch
block. A local class or interface ends with its own statement group, even
when control falls through. A variable used under a later label keeps the
type it had at its declaration. A case pattern binds in its guard and its
own arm. A Java lambda parameter belongs to that lambda,
with or without parentheses. A local declared in a Java instance or static
initializer belongs to that block. An anonymous object’s fields, methods
and member types belong to its own body, whether it appears in a method,
a constructor, a field declaration or an initializer block. A method there
can read a field declared later in the same body. For `task.read()`,
`task.read` or `task::read`, the candidate list includes local anonymous
members of the object that initializes the visible `task` declaration.
This also works directly on `new Object() { … }`. Other anonymous objects
in the file don’t compete for the first 64 results.

When one declaration remains after applying those scopes, a value read
such as `return count;` needs a value declared in the same class body.
A method named `count` or a type named `count` cannot supply that value.
An anonymous class can inherit a field that hides an enclosing variable,
even the variable being initialized. The viewer keeps candidates when it
can’t establish which body owns the value or when an inherited member
type could hide the remaining type. This includes a base outside the
snapshot, such as `Map` with its member type `Entry`. A local type already
declared in the current initializer still takes precedence.

In an anonymous object, `this.count` and `this.count()` refer to that
object, even when the enclosing class declares the same name. A lambda
keeps the surrounding `this`. The same ownership check applies to a
field used as a qualifier, such as `count.intValue()`, even while the
index is incomplete.

For Java `instanceof`, navigation follows the match through parentheses, `!`,
short-circuit conditions and the matching branch. For example, in
`if (!(x instanceof String text)) return;` the rest of the block sees `text`.
When a more complex exit might bypass the match, navigation offers candidates.
This includes a guard wrapped in one or more labels. A `break` to a label
can leave the statement without a match.

**Methods on Java variables.** In `void show(View view) { view.render(); }`,
the viewer can preload the signature and documentation of `View.render`.
It looks up `view` at the call and `View` where the variable was declared.
The target is the method declared on that class or interface. Assigning an
implementation to `view` leaves that declaration unchanged. The viewer
doesn’t try to predict which override runs. The signature and comment
travel with the file’s links, so hover can show them even after the
daemon evicts the index.

The same lookup works for a typed local, a parameter, a field in the
current class (including `this.view`), a loop variable, a resource and a
single catch type. A local shadows a field from the start of its own
initializer, including in a basic `for` loop or a `try` resource. In
`B v = combine(v = new B(), v.render());`, the call uses the local’s
declared type `B`. Writing `this.v` still selects the field.

Java looks up method names separately from values. In `int count = count();`,
the call looks for a method even though the local is already in scope.
When setting aside a value or a type leaves one method, the viewer
checks that it belongs to the calling class and accepts that many
arguments. This check also applies when the other declaration belongs
to another initializer, an anonymous object, a different switch group
or another file in the same package.
If an inherited overload could win, the viewer keeps candidates.
This includes calls in an enum constant’s own class body, which
inherits methods from the enum. A record component such as `label`
provides `label()`, so a call with no arguments can’t be attributed
to a declaration such as `label(int... indices)` on its own.
A method in another file’s implicit class can appear in the ranked
list, but it can’t supply a package function for a call like `count()`.

A direct constructor can supply the type in
`var view = new Page();` and `new Page().render()`. A factory call alone
doesn’t establish it. Type arguments on a simple class name leave the
declaring class unchanged. An array of that class has a different type.

Older Java code can declare a type named `var`. If that name could be
in scope and `Page` could extend or implement it, the viewer keeps
candidates for a local or resource declared with bare `var`. A class
with no explicit base or interfaces can’t have that other type as a
supertype. In `var<String> view = new Page();` the type arguments
make the declaration explicit, so the viewer looks for the method on
`var` itself.

Navigation checks lexical types and type parameters, single-type imports,
the same package and, with a complete index, a single package wildcard.
Spaces, line breaks and comments around the dots in a package or import
leave its identity unchanged. A type parameter or an inherited member type
can still hide the imported or same-package type. In that case, pointing
at the type name itself also gives candidates. If the package name is unreadable, a
possible sibling keeps the call on the list.

Without a package declaration, a sibling in the same directory can
supply a method. A type in another directory can still share the
unnamed package. For example, a class in the main sources can hide a
wildcard import or a package prefix in the tests. In that case the
viewer keeps candidates.

In a compact source file, a method outside any explicit class means
the file’s classes and interfaces belong to an implicit class. They
don’t supply package siblings to other files. The viewer keeps
candidates for calls inside the compact file. If `Helper.java` was
compiled separately, the implicit class can itself be visible as
`Helper`. The viewer also keeps candidates when that could change
the meaning of a name such as `Helper.View`.

A package wildcard can only supply an accessible top-level type. For example,
a package-private `String` in another package stays a candidate when pointing
at `String`, even if it is the only saved match.

When the viewer can’t prove a jump for a type name or qualifier, it keeps
the matching top-level declaration ahead of unrelated namesakes before
limiting the list to 64. Single-type imports take precedence over siblings,
then package wildcards. This ranking uses package paths as written, so
normalizing whitespace or comments for type lookup doesn’t displace a
previous candidate. In `View.draw()`, `View.x` or `View::draw`, an
inherited or statically imported field can hide the type. When the
qualifier has no local binding and such a value is a candidate, the
viewer keeps the general list in its usual order, even on a partial index.
A static import can bring in a static field or interface constant, but
only inheritance can bring in an instance field this way. An inaccessible
field can hide a field in a base class without hiding the imported type.
When the list is full, the viewer keeps the field from the matching owner,
including a nested class. A static import through an enum or record can
also name a field declared by one of its interfaces. A record component
hides a field with the same name and can’t be statically imported.

An inner class’s inherited fields take precedence over fields inherited by
its enclosing classes. If an inner base is unresolved, an enclosing base
can’t reserve a slot by spelling alone or through a resolved field.
Owner names include every enclosing class, so a static import from
`lib.Child` doesn’t favor a field declared in `lib.Z.Child`.

If the viewer identifies `Child` in `extends Child` but can’t follow its
ancestors, it doesn’t give another `Child` a slot in the list. When only
the name is available, a member class can hide a single import, and a
single import or a same-package class takes precedence over wildcards.
A wildcard can’t supply a package-private class from another package.
An ordinary import can supply an inner class. A static import can only
supply a static member type, even when a static method shares the inner
class’s name. Member interfaces, enums and records are implicitly static.
Types declared in an interface are public and static, including those
used to qualify a longer import. A private member type cannot be imported
even from the same package.
In `Outer.Child`, a visible type `Outer` hides a package of that name.

Inherited fields take precedence over single static imports, which take
precedence over static wildcards. If the viewer can’t check a base or an
imported owner, a lower-priority field can’t claim the last slot, even
when its owner matches the written import. A single static import can
also hide a wildcard type. Otherwise the usual type preferences apply.
At the unresolved level, a field matching the written owner takes priority
over a type import that matches only after normalization. Without an
owner match, the list keeps a lone possible field alongside the type.
With several possible fields it keeps the existing order through the
cutoff. These candidates don’t establish a jump.

In `case View`, a visible type called `View` can’t
settle the value. Likewise in `@Note(value = 1)`, `Note` names a type
and `value` names an element. Unbound values keep the general list,
including while the index is incomplete.

A wildcard competes with the implicit `java.lang.*` import. For example,
`import model.*` alone can’t settle a reference to `Module`. An explicit
`import model.Module` or a same-package declaration takes precedence.
The viewer checks saved declarations and the public top-level names of
`java.lang` through Java SE 27, including earlier and preview APIs, since
the project’s source level is unknown. Only saved code supplies a target.

In `api.View`, the viewer uses package `api` only if the first name can’t
denote a type. With `import library.*`, a dependency can supply a class
called `library.api` with a member type `View`. Seeing `package-info.java`
or another class in `library` leaves that possibility open. The viewer
keeps candidates for qualified names with a wildcard import, including
constructors and base classes. The exception is `java.lang.*`, whose
names the viewer already checks. An explicit `import api.View` can
still settle the simple name `View`.

The viewer checks each part of a package path in a qualified name or
import. One module might declare a class `lib.Widgets` with a member
`View` while another declares a package `lib.Widgets` with a top-level
`View`. Both `import lib.Widgets.View` and a fully qualified use keep
candidates when the saved code leaves that distinction open. A skipped
source in `lib` can also leave the owner uncertain.

When a snapshot contains module descriptors, a cross-file jump based on
the declared type needs a unique `module-info.java` at each file’s source
root. The viewer matches the declared package against the directories
above the file. For `src/main/java/app/Use.java` in package `app`, it
looks in `src/main/java`. A descriptor in `src/main/java9` or at the
project root leaves ownership uncertain. Two files can share an
ancestor directory and still belong to separate modules.

Across module boundaries, the caller must directly require the
owner’s module and that module must export the package to the caller.
For a dotted package the viewer keeps candidates if the caller has
another dependency or the owner passes one on through
`requires transitive`, including `requires static transitive`. Either can make
`java.desktop` readable, for example. The caller can then see the nested
`javax.swing.RowFilter.Entry` even when a different module exports a
package named `javax.swing.RowFilter`.

Every module can read `java.base`. A package path below `java.*`,
`javax.crypto`, `javax.net` or `javax.security` might already name a
platform type, such as `javax.security.auth.login.AppConfigurationEntry`.
The viewer keeps candidates when the rest of the path could name a
member of that type.

Java translates Unicode escapes before reading comments and identifiers.
An escape can hide a type or an overload even in a comment. Java also
ignores certain control and format characters when comparing identifiers.
For example, a zero-width joiner in a parameter name can hide a field
with the same visible spelling. Where the raw syntax can miss a declaration,
the viewer keeps candidates for calls in that file and for lookups that
need its package to be complete. If the package itself is uncertain, any
package may be affected. Ordinary escapes inside string and character
literals that leave their boundaries intact still allow navigation.

A carriage return alone ends a Java `//` comment. If the parser reads
past it, the viewer keeps the original candidates. A second parse with
normalized line endings can rule out a conflict with other types in the
package when the file declares a single top-level type. Only the original
source supplies locations. Ordinary CRLF line endings work as usual.

A member type declared in an anonymous class or an enum constant’s body
stays inside that body. A method must belong to the exact declaration,
even when another class has the same short name.

An inherited type can hide even an explicit import. For example, a class
that implements `java.util.Map` can use `Entry` for `Map.Entry`. The viewer
checks the enclosing classes and interfaces, including anonymous classes,
enums and records. This includes annotation types and the `EnumDesc`
type an enum inherits implicitly. If a member type might hide the name,
or a base is unknown or ambiguous, the viewer keeps candidates.
The check follows up to 16 base references, including indirect ones.
Longer chains and cycles keep candidates.

Some common external APIs, including `java.io.Serializable`,
`java.util.EventListener`, `javax.servlet.http.HttpServlet`,
`javax.portlet.GenericPortlet` and `junit.framework.TestCase`, expose no
inheritable member types. An exact package and name can settle that
part of the check. A declaration in the snapshot takes precedence, and
only saved source can supply a method card.

Duplicate types, unresolved imports, static methods and overloads also
keep the usual candidates. The argument count can rule out a method but
never select one overload. For a type with an explicit base class or
interfaces, only a direct zero-argument method with fixed arity can
settle the call. Navigation doesn’t search base classes for methods.

While indexing runs, cross-file method links wait for the whole side.
Afterwards, a skipped file from another language or a different Java
package needn’t prevent a jump. The loader looks for a complete package
declaration in the first 8 KiB of a skipped Java source. If it can’t read
the package, or the table of 1,024 skipped packages fills up, navigation
keeps cross-file calls as candidates. A missing file that could belong
to the owner’s package also keeps the list. The side still reports incomplete
coverage.

A skipped file can also make an indexed base ambiguous. In one case
the viewer can rule out a duplicate. The package has just one skipped
file, at most 16 KiB, with one different top-level type. Its syntax
must be intact and the bad bytes confined to a comment or a string.
This check never supplies a missing base or a method declaration.

In C++, a name declared in an `if`, `switch`, `while` or `for` condition
is visible through the end of the statement, including an `else` branch or
loop update. An initializer before the condition still sees the enclosing name.
The parser lacks declarations in ordinary `for` conditions, so navigation
checks a possible initializer between the two semicolons as
`if (init; condition)` and keeps the original loop scope and source positions.
This check also runs when the parser reads `Node *node = next` as arithmetic
without reporting an error. For `int (*value) = ptr` and similar conditions,
navigation checks the declarator through comments and parentheses. When
the same spelling could assign to a call, as in `Number(*value) = ptr`,
navigation checks whether `Number` names a type or a value. A method sees
members declared anywhere in its class, including below the method. A closer
class, union, enum or template type parameter can hide a callable. A use of
a type, such as a function's return type, does not declare it again. For
a `using` declaration, a base class or an out-of-line method, navigation
checks simple qualifiers with a unique owner in the file. A local
`using namespace` applies from the directive to the end of its block.
Names from that namespace participate at the nearest namespace enclosing
both, after closer declarations. Navigation follows namespace aliases in the
file and checks each parent of a compact definition such as `namespace a::b`.
Reopening a namespace sees its earlier declarations and directives. Inline
and unnamed namespaces make their names visible in the enclosing namespace.
In `using api::Number`, navigation looks up `api` where the declaration
appears. Inside an out-of-line definition such as `int detail::Reader::run()`,
lookup checks local scopes first, including the function's own template
parameters, then `detail::Reader`, `detail` and its parents. For example,
in `template<class Number> int d::run(int *value)`, the type parameter
hides a function named `Number` in the namespace named by `d`. With
`template<auto Number>`, the value parameter hides a namespace type.
A class template's inline methods see class members before the class
template parameters. Names declared inside a template-template parameter
stay inside its parameter list. The local parameters in a C++20
`requires(T value) { ... }` expression are visible in its requirements.
An outer `value` is visible again after the closing brace.
A function parameter, including a defaulted
parameter or pack, is visible after its declarator in later parameters,
the `noexcept` expression and the trailing return type. In a function
returning a function pointer, the returned type can also use those
names. A callback's own parameters go out of scope at the end of its
declarator.
When the parser cuts a callback `typedef` short, navigation retries the
whole declaration without `typedef`. An initializer such as
`decltype(int{value})` or a nested lambda still belongs to the callback.
A lambda inside a typedef can declare callbacks of its own. Their parameters
stay within their respective declarators, and the enclosing callback's
parameters are visible again after the lambda. If a nested suffix fails
to parse, navigation retries the enclosing declaration without that suffix.
In a member pointer such as
`(Reader::*F)` the retry also leaves out `Reader::`. This can omit a
reference to the owner. Each callback in a comma-separated declaration
has its own parameters, including in `const & noexcept(...)` and in the
trailing return type. Navigation checks that the parameter list and
statement end at the same source positions in the new parse. The names
still declare type aliases. The documentation card uses comments above
the original `typedef` keyword, including comments between a leading
attribute and the keyword. A comment between the keyword and the type stays inside the
declaration. Navigation omits an unverified suffix so a
use in `noexcept` cannot be mistaken for a new parameter.
In `template<int (*F)(int Number)>`, the body can use
`F`, while the callback's `Number` leaves an outer type of that name
visible. If `api` in `using api::Number` is itself
a template parameter, navigation keeps both interpretations instead of
following an outer namespace named `api`. The definition's owner also
determines where a local namespace directive contributes. Navigation
resolves the qualifier at the definition, component by component, so a
namespace alias or a reopened namespace keeps its identity.
When lookup needs an owner it cannot establish, navigation keeps both
interpretations. This can happen with a class alias, a template argument,
a macro in the qualifier or a missing closing brace on the function.
A directive in a sibling namespace or a block that has ended does not
contribute. Later components of a qualified name follow the
named namespace's own directives, including nested inline and unnamed
namespaces. The search visits each namespace once per step and checks
up to 256 directives per step. Conflicting owners, missing targets, a
transitive import that could change the enclosing scope or an exhausted
search can leave both interpretations possible. In that case navigation
offers candidates for the condition name. A callable named `Number` hides
the alias within its scope. For example,
a callable declared in an `if` initializer stops hiding the alias when the
`if` and its optional `else` end. A function-like macro in the file can
also make the spelling look like a call. An unconditional `#undef` ends
that evidence. Comments can separate `#`, `undef` and the macro name,
or follow the name without a space. When the macro change depends on a
preprocessor condition, navigation keeps both candidates. It does not
expand the macro or read build flags.
Only a declaration introduces a new name.
In a range-based `for`, the initializer's locals last through the loop. The
iteration variable or structured binding is visible in the body. The range
expression still sees enclosing names. In a C++ lambda such as `[x = x + 1] {
return x; }`, the initializer reads the enclosing `x` and the body uses the
new capture. A simple capture such as `[x]` follows the enclosing declaration.
A lowercase `.h` file can stand alone. When the C parser reports errors,
navigation uses a clean C++ parse if available. It also recognizes intact
condition declarations and init-statements, range-based
loops, namespaces (including aliases and using directives), `decltype`, templates and
lambda captures in the syntax tree even if other code has errors. Comments
and quoted text do not select C++. When C reads a pointer or reference
declaration as arithmetic followed by assignment, navigation checks the
C++ condition before choosing the grammar.
For direct initialization with braces or parentheses, navigation retries a
failed parse with `=` at the same position. Inside braces the parser can read
`[&x = y]` as an array designator, so the retry also blanks the `&` of a
reference initializer. Both forms bind the same name in the body. Navigation
keeps only edits that parse as initializers in the matching lambda capture list. Array bounds,
subscripts and errors elsewhere in the file do not need to change for this
to work. When the capture list itself is damaged, a body use can list both
the possible capture and the enclosing declaration.

In C#, a simple type name is looked up in each enclosing type, then in each enclosing
namespace. At each namespace, declarations and aliases come before namespace imports.
For example, inside `Domain.View`, a `using` in that block can supply a type before
lookup reaches `Domain`. A `using` above the namespace comes after both. A qualified
name follows its namespace, type or alias one segment at a time. If a qualifier is
unclear, navigation offers matching names instead of jumping on the last name alone.

C# `out` declarations, patterns and deconstruction introduce locals. A guard
such as `if (x is not int n) return;` leaves `n` in the enclosing block.
Locals and local functions declared directly under a switch label share the
switch block across sections. Braces give a section its own inner block.
A case pattern or guard introduces names only in that section. A switch
expression arm or a `foreach` binding ends with that arm or loop. A catch
parameter is visible in its filter and handler. A resource in `using (...)`
and a pointer in `fixed (...)` end with the statement. A `using var`
declaration stays visible through the rest of its block. Navigation
uses lexical scope without proving definite assignment. Competing declarations
in the same scope give a list, even in unfinished code.

In a LINQ query, a range variable becomes visible after its source and a
continuation (`into` after `select` or `group`) starts a new set of variables.
A join uses the earlier variables on the left of `equals` and the joined
variable on the right. A group join keeps the group name in place of the
joined variable. An explicit `this.name` still looks up the member.

Inside a C# setter, `init` or event accessor, the incoming `value` parameter
has no declaration to jump to, even when spelled `@value`. The same holds
for bare `field` in a property body, where C# 14 can supply a backing field.
A lambda parameter shadows an outer name only within that lambda. Both
`value => value` and `(@value) => value` lead to the parameter, even in a
setter. A getter can still read a member named `value`, and `this.value`,
`this.field` and `@field` keep their ordinary lookup rules.

For `using static`, a jump needs a public static member, public constant, enum
member or public nested type. Extension methods do not supply a bare call. If
the import matches a name but the declaration does not establish eligibility,
*Best matches* includes alternatives from other scopes. The parser does not
check assembly access or choose between overloads.

A C# base list on any part of a type can also change lookup. Before continuing
to an enclosing type or namespace, navigation lists matches if an indexed
member could be inherited. A directly declared nested type still takes
precedence in a type reference.

For a call or method group, a declaration in the derived type can leave an
inherited overload in play. For example, `Render(int)` does not settle
`Render()` or `this.Render()`. If another indexed type could supply the
method, navigation lists the candidates. It also lists matches when explicit
type arguments do not fit a direct declaration. The parser does not trace
base chains, so the list can include unrelated methods.

Even without a base list, `this.Render()` can use an extension method if
`Render(int)` is the only direct overload. Navigation checks the argument
count against direct methods and indexed extensions, allowing for optional
parameters and `params`. An extension taking only the receiver cannot supply
`this.Render(1)`. A non-generic instance method with no parameters takes
precedence for `this.Render()`. When argument types, names or a delegate
could change the choice, *Best matches* includes the competing methods.
This can include extensions from unrelated namespaces or for other receivers.
Bare calls such as `Render()` do not use extension lookup.

Both `Render(this Canvas source, ...)` and methods inside
`extension<T>(Canvas<T> source)` count as extensions. Explicit type arguments
cover the block's type parameters first, then the method's. If the grammar
loses the enclosing class at a generic block, navigation reparses the header
as a generic method to recover the block and its neighbours. A call to
`Load` can match a declaration spelled `@Load` or `\u004Coad`. The location
and signature still show the original spelling.

In Rust, a binding in an `if let` or `while let` is visible in later conditions and the
body. Its initializer and any `else` branch still see the outer name. A match pattern
binds names in its own guard and arm. If alternatives bind the same name in different
places, navigation lists those places.

In Python, a comprehension evaluates its first iterable in the enclosing scope. Each
`for` target is visible in later clauses and in the result expression, including both
the key and the value of a dictionary comprehension. These names stay inside the
comprehension.

Python defaults use the scope that defines the function. A class body sees earlier
class bindings, including in method defaults. Methods themselves skip that scope.
A name declared anywhere in the class falls back to the module when it has no
class value yet, even inside an enclosing function. A bare annotation such as
`rate: int` declares a field for `self.rate` and leaves the value of `rate`
unchanged. Deleting a name removes its class value until the next binding.
If the deletion depends on a branch or an exception handler, navigation lists
the possible destinations.

A closure can see later assignments and imports in an enclosing function or module.
For `api.read()`, navigation checks which scope binds `api` before following a
module import. If an inner scope imports an object with that name, the receiver
type is unknown and navigation lists matches for `read`. A `with` target stays in
the surrounding scope, while an `except` alias is cleared when the handler ends.

In JavaScript and TypeScript, a `let` or `const` declaration shadows the outer name
throughout its block. A closure written before that declaration can use the binding
when it runs. The cases of a `switch` share a block. The expression that selects
the case runs outside it. A `var` in a branch or loop belongs to the whole function
body, excluding parameter defaults, or to the surrounding script, module or
class static block. Named function, generator and class expressions bind their
names only inside the expression. Parameter defaults, class fields and method
bodies can use that name. Parameters and local declarations can shadow it.
The constructor in `new Model()` uses the value binding of `Model`, which can
also be a parameter or local variable.

Following a method or field name at its declaration selects that declaration.
A bare name in the body still uses lexical scope. In a class declaration,
`this.get()` looks for a member of that class, distinguishing instance and
static members. When only the other kind is present, navigation lists matches
because a base class may supply `get`. An arrow function keeps the surrounding
`this`. A computed method or field name such as `[this.key()]` also uses the
surrounding `this`. Inside a class expression, an object method or an ordinary
nested function, `this.get()` lists matches for `get`, including methods on
the inner class or object.

A write to `this.get` can replace a class method. Navigation lists matches
for that property, including the replacement when its key is visible. A write
to `Reader.prototype.get` affects instances, while a write to `Reader.get`
affects static calls. An instance field or a property set by a base constructor
can also hide a method on a derived prototype. For a derived class, navigation
lists matches when an indexed instance property could compete. It does not
follow the base chain, so unrelated classes can contribute matches.
A computed class key such as `[key]` can match any public name on that
receiver. A computed instance field can also hide a derived method.
A computed method stays on the prototype, so it does not hide a derived
override. Literal keys such as `['read']` compete only for that name.

For `api.read()`, hoisting `var api` says where to find the variable. Following
`read` into a CommonJS module also needs a literal `require` initializer for
that exact binding. Navigation uses it after the initializer within the same
block or switch clause. It lists candidates before initialization, across
branches, or when another declaration or assignment could change the value.
That includes assignments in closures. A shadowed `require` supplies no module
evidence.

A write to `api.read` or `api["read"]` also makes navigation list matches for
`read` on that binding, including when the write is in a branch or closure.
Updates, deletions and destructuring assignments count as writes, including
parenthesized targets such as `({fn: (api.read)} = source)` and
`[...[(api["read"])]] = values`.

For both modules and classes, navigation also checks the target and keys of
`Object.assign`, `Object.defineProperty`, `Object.defineProperties` and
`Reflect.defineProperty`, as well as `Reflect.set` with its optional receiver.
Parentheses, literal brackets and global qualifiers work here too, as in
`(globalThis.Object["assign"])(api, {read: other.read})`. Navigation expands
spread arrays written in the call, such as `Object.assign(...[api, patch])`.
This includes arrays built with `Array.of` and `concat` on a visible array.
It follows `call`, `apply` and `Reflect.apply`. An applied object literal
supplies arguments by index, even when the properties are written out of
order. Numeric keys and lengths include forms such as `0x0` and `2e0`.
Fractional lengths round down to a whole number of slots. When a computed
key or length is uncertain, navigation considers the possible positions of
the visible values. An unknown spread can fill a slot or leave it for a
visible argument.

Navigation checks the possible functions and argument lists in a call.
For example, `Object.assign(...(ok ? [api, patch] : []))` can change
`api`, while `Object.assign(...(ok ? [api] : [{}, patch]))` cannot.
Each branch keeps its own arguments. Calls with more alternatives or
nested wrappers than the extraction limit allows leave the file unindexed.

Creating a bound function performs no write. When the same expression invokes
it, as in `Object.assign.bind(null, api)(patch)`, navigation combines the
bound arguments with the arguments of the call. An opaque applied list can
still supply unknown sources for a bound target. Navigation does not follow
a bound function stored in a variable or infer a target hidden inside a
variable holding an argument array.

For property writes and built-in targets, navigation follows the expressions
that can supply the object. Both branches of a conditional count, as do both
operands of `||` and `??`. Only the right operand of `&&` can supply an object.
For example, `Object.assign(api ?? {}, patch)` and
`(enabled && api || {}).read = fn` both make `api.read` uncertain. The test
of a conditional and earlier operands of a comma expression are not targets.

A write through a call that returns its target counts against that target.
For example, `Object.assign(api, {version: 2}).read = fn` changes both
`version` and `read`. This works through nested calls, including the Object
descriptor methods, `Object(obj)`, `new Object(obj)`, `seal`, `freeze`, `preventExtensions` and
`setPrototypeOf`. The Reflect methods that return booleans end the chain.
A dynamic method name on Object or Reflect can mean a write to any public
key. Navigation does not infer the return value of a user-defined function.
An unknown source or computed key can affect every public property on that receiver.
Navigation checks the whole file without trying to predict execution order or
track aliases of the object.

Syntactic hints such as a type annotation or `self` inside a type can narrow the list in
step 5. We have yet to measure how much each hint adds.

Each snapshot indexes its parsed blobs by language family and name. References point back
to occurrences in those same blobs. Indexing another snapshot reuses the extracted facts
while the earlier index is resident. Resolution stays specific to the snapshot and path.

**Current import coverage.** These are parser rules. The proposed first-class levels below
still need larger measurements.

| Language | Evidence used for cross-file definitions |
| --- | --- |
| Rust | Simple and grouped `use` paths from `crate`, `self` and `super`, including aliases, with conventional source paths |
| TypeScript and JavaScript | Relative named exports and namespace imports, including index files, and literal CommonJS bindings |
| Python | Relative imports and modules at the repository or `src` root, including package initializers |
| Go | Same-directory packages and direct imports under the root `go.mod` module or matching directories |
| C and C++ | Direct quoted includes relative to the source. Header declarations are valid targets. |
| Java | Same package, class imports and package wildcards |
| C# | Global and declared namespaces across directories, including file-scoped declarations, aliases, global and static using directives and partial types |
| PHP | Declared namespaces, explicit class uses and aliases, and literal relative includes |

Unresolved paths, build-specific search paths, generated symbols, complex re-exports and
dynamic imports can fall back to a list or no target. The current index does not evaluate
TypeScript project aliases or Composer autoload maps. A receiver type hint helps order a
list. It cannot turn a name match into a jump. Syntactic uses are ordered by changed file
first. They can include homonyms. A known local narrows uses to its scope.

**What this costs to build.** Most tree-sitter grammars ship a query for definitions. Few ship a
complete one for scopes, and none ship type relations or import resolution in the form needed here.
Those queries and resolvers are written and tested per language as part of this project, which is
why languages are supported at different levels (see [Languages](#languages)).

**What to expect.** The parser can follow local variables, functions and types
with distinct names, and the imports described above. For `x.load()` it may see
several definitions of `load` without knowing the type of `x`. It cannot see
definitions generated by a build or read dependencies outside the snapshot.

**How ambiguity is shown.** A ranked list gives each candidate's signature and
path. Choose the one you meant. The badges **Scoped**, **Resolved** and **Best
matches** describe the evidence. Even a single best match requires a choice.
The [navigation results](measurements.md#navigation) cover wrong jumps found
during development and the limits of the test sample.

**Find references** lists syntactic uses of the name. Local scope can narrow
the results. Unrelated names can still appear, and an alias may hide a use.

**Go to implementation** is planned. It would use declarations to find
implementing types, methods and subclasses. Structural interfaces such as
Go's and TypeScript's would need a separate kind of evidence.

### Tier 1: a precise index

This proposal would let the daemon use an index attached by an agent, find a
local index or ask a tool on the machine to build one. The sections below
describe the proposed behavior.

An agent with a working build could run an indexer for the head commit and
attach the result. The proposed command is `rvw index attach`. The proposed
format is SCIP, which has indexers for several of the languages above.

The daemon stores the index against the commit. Where it covers a file, go-to-definition and
find-references are exact, including method calls resolved through types, and hover can show
documentation and inferred types. Where it does not, tier 0 answers.

An index is only as good as the tree it was built from. On attach, the daemon samples occurrences
from the index and checks them against the blobs at that commit. An index built from a different or
dirty tree fails the check and is refused. A sample catches the wrong tree and can miss a change in
one place, so each file is also checked in full the first time it is served: every place the index
names in it has to hold the name the index says. A file that fails falls back to tier 0. An index covers one commit, so the base side of a diff
uses tier 0 unless a second index is attached for it.

Attaching is a CLI command (`rvw index attach`), not an MCP tool, because it is rare and would
otherwise sit in every agent's tool list.

This moves the expensive part, having a compiled project, to the place where one already exists.

#### Using what is already there

Precision should not need a command when the means for it are already on the machine. When a
snapshot is opened, the daemon looks for two things.

**An index file that already exists.** If the repository or working tree contains an index in a
standard format (a SCIP or LSIF file in the usual place), the daemon uses it without being asked.
An index found inside the snapshot is repository content like any other file, so it is checked
before it is believed, at both ends of every answer: the file the name is in has to match what
the index recorded, and so does the file the answer points into. Where either does not match,
tier 0 answers. So a stale index helps where it is still right and is ignored where it is not.
Answers from a found index are labelled as coming from an index in the repository, which is a
different label from one that you or your agent attached.

*(Proposed, after an outside review on 2026-12-11.)* Checking both ends is not proof. An attached
index says which commit it was built from. A found one does not, and a change somewhere else can
alter what a name resolves to while both files stay the same: an import alias in a project file,
for example. So a found index's answer is used for a jump only where tier 0 does not reach a
different answer through an import. Where the two differ, both are listed. Some index files also
leave out the text they were built from, and can only be checked by the names at the places they
record.

A `tags` file, where there is one, is one more source of name matches. It records names and not
meaning, so its answers are lists, like any other lookup by name.

This will not find much. Most toolchains do not leave a portable index on disk. At the time of
writing, rust-analyzer keeps its analysis in memory, clangd's on-disk index is in its own format,
and editors' caches are private to them. A project that has been compiled is not, by that fact, a
project that has been indexed.

**Tools that could build one.** What a compiled project on a developer's machine usually does have
is the tool that can produce an index, and a build that tool can reuse: a language server or
indexer on the `PATH`, next to a build directory, installed dependencies or a
`compile_commands.json`. When the daemon sees that, and the snapshot is a working tree that the
tool can read in place, it can offer precise navigation for that repository. The offer appears
where it is useful, beside a result that is only a best match, and takes one click. Once accepted
for a repository, the index is built in the background and kept up to date.

It is an offer and not automatic for two reasons. These tools can take minutes and gigabytes on a
large project, which would break the promise that opening a repository is instant. And some of them
run code from the project (build scripts, macros). For your own checkout that you already build,
that is nothing new. For a change an agent has just written, it is a choice to make knowingly. A
setting makes it automatic for those who want that.

Whatever is found or built is stored against the snapshot's contents like everything else, so it is
reused across reviews and sessions.

Before adding this tier, check which toolchains leave a usable index or build state and
measure each indexer on a built project.

### Tier 2: a live language server

This tier is also a proposal. A future setting would let the owner enable it
for a repository.

The daemon writes the head snapshot to a directory in its cache (or uses the agent's worktree, if
that worktree is clean and sits at the head commit), starts the language server there, and forwards
definition, reference and hover requests to it.

Costs: a warm-up of seconds to minutes, significant memory, and nothing for the base side. Some
language servers run build scripts and macros from the repository, which means executing code from
the change being reviewed. This tier is therefore off until it is turned on for a repository.
That is a setting, so you can turn it on or ask an agent to.

### Prior art

GitHub's stack graphs took the same starting point: precise navigation from the parse tree alone,
computed per file and combined at query time, with no build. That project was archived in September
2025, so it is not a dependency here. Its per-file, incremental structure is the right shape and is
what the blob-keyed cache gives. Its name-resolution rules per language were costly to write, which
is the reason tier 0 stops at imports plus ranked lookup, and leaves full precision to tier 1.

## Languages

The MVP detects the language from the filename, extension or first line.
Grammars and queries ship in the executable. Reviewing Java needs no JDK,
and reviewing Rust needs no Cargo. See [zero setup](zero-setup.md),
[syntax highlighting](#syntax-highlighting) and the
[current import coverage](#tier-0-the-parser).

The following levels are proposed goals. Folding, outlines and go to
implementation remain future work.

| Level | What works | What it needs |
| --- | --- | --- |
| **Highlight** | Syntax highlighting, folding | A grammar and a highlight query |
| **Navigate** | Plus outlines, go-to-definition by scope and name lookup, find-references, go-to-implementation | Queries for definitions, scopes and type relations |
| **First class** | Plus import resolution, and a measured accuracy bar | An import resolver, written in Rust, and a place in the benchmark |

These are the goals for language support.

- **First class:** Rust, TypeScript and JavaScript (with JSX), Python, Go, C and C++, Java, C#,
  PHP.
- **Navigate:** Kotlin, Swift, Ruby, Zig, Lua.
- **Highlight:** JSON, TOML, YAML, HTML, CSS, SQL, shell and other config and markup formats.
- **Rendered:** Markdown, which is highlighted as source and also shown as a document. See
  [Markdown](#markdown).

C# and PHP are among the proposed first-class languages. Both still need to
meet the bar under [Measuring it](#measuring-it).

- **C#.** The resolver follows declared namespaces across directories. It
  understands global, static and aliased `using` directives, file-scoped
  namespaces and partial types. Overloads and inherited members can require
  a choice.
- **PHP.** The resolver uses declared namespaces, class imports and literal
  relative includes. Resolving PSR-4 paths from `composer.json` is planned.
  Dependencies outside the snapshot and paths built at runtime can leave a
  lookup without a target.

The daemon includes the grammars and queries. A release build can open a supported source
file on a machine with no language tools installed. See [measurements](measurements.md)
for the size of the release binary and the separate desktop runtime.

## Positions

Lines and columns start at 1. Columns count Unicode characters (scalar values).
Both ends of an anchor are inclusive. Parser byte offsets and imported index positions
are converted at the boundary.

## Degraded cases

Real repositories contain things a viewer cannot treat as ordinary source. Each has a defined
behaviour, so that nothing is slow or wrong by surprise.

| Case | Behaviour |
| --- | --- |
| Very large file, or very long lines (minified code) | Shown without highlighting or parsing above a size and line-length limit, with a notice. Still diffed, up to a higher limit, then summarised as "changed". |
| A parse that runs too long | Cancelled at a time limit. The file is shown as plain text. |
| A file with no symbols to list: plain text, a language at the Highlight level, or a parse that was cancelled | The symbols list says there is nothing to list for this file. Search in the file still works. |
| Binary file | Listed with its sizes before and after. Not shown. |
| LFS pointer | Shown as a pointer with the object's size. The content is not fetched. |
| Submodule | Shown as a change of commit id. The submodule's contents are not read. |
| Text that is not UTF-8 | Decoded leniently for display, with a notice. Not parsed. |
| Working content over the size or total limit | The file stays listed with its size and a `Large` notice. No content id or line comparison is available. |
| External clean, smudge or process filter | Clean entries use the index. Changed files keep raw bytes and show `RawFilter`. Filters, external diff drivers and text conversion never run. |
| CRLF and mixed line endings | Clean entries keep the indexed representation. For changed text the reader handles CRLF conversion from `text`, `eol` and repository `core.autocrlf` settings. Plain directories retain original bytes. Line endings are normalised for display. A change that only alters line endings is shown as such. |
| Renames | Detected by similarity, with git's default threshold. Because the agent's own `git diff` may pair files differently, an item may name either path. |
| Too many candidates for rename detection | Detection is skipped above a limit and the files show as added and removed, with a notice. |
| Shallow or partial clone, or any commit whose objects are missing locally | The submission is refused with a message naming what is missing. The daemon never fetches. |
| A diff with no changes | A review submission with a base is refused. The viewer can still compare the two snapshots. |
| No merge base, or several | The submission is refused for `merge_base`, with a suggestion to use `direct`. |

The current line comparison limit is 2 MiB or 100,000 lines on either side (proposed).
Larger versions return metadata and a notice. A NUL byte marks binary content. Invalid
UTF-8 is replaced for display, and original terminators are kept separately on rows.
An unpaired snapshot supplies head line numbers only. Split rows refer to the unified
rows, pairing each block of removals with additions in order (proposed).

## Measuring it

The MVP uses hand-checked targets on changed lines in ten repositories. The
[measurement report](measurements.md#navigation) gives jump counts, list coverage and
latency. The sample exposed errors during development and is too small to rate any
language first class. A larger comparison with language servers remains a proposal.
See the [original study design](roadmap.md#spike-1-navigation-without-a-language-server).

A wider study should include identifiers from libraries as well as local code.
For a name from a library, the useful answer is “defined outside this repository.”
A jump to a local namesake would mislead the reader.

Proposed bar for a first-class language:

| Measure | Bar |
| --- | --- |
| A jump (steps 1 to 4) that lands on the wrong definition | under 1% of the jumps made |
| Identifiers where it jumps at all | reported, with no bar. It is there so that a low error rate cannot be had by rarely jumping |
| For names defined in the repository: the correct definition is where it jumped, or first in the list | at least 85% |
| For names defined in the repository: the correct definition is jumped to or in the first five | at least 95% |
| For names defined outside the repository: reported as outside, or a list clearly marked as best matches | at least 90% |
| Lookup time with a warm index | under 50 ms at the 95th percentile |

*(Proposed, after an outside review on 2026-12-11.)* Three things make the bar something that can
fail:

- **The error rate is counted over jumps**, not over every identifier sampled. Counted over all
  identifiers, a resolver would pass by refusing to jump.
- **The sample has to be large enough for the claim.** No wrong jump in 200 shows only that the
  rate is probably under 1.5%. Showing under 1% takes at least 300 jumps with none wrong, and more
  when some are. So the first 200 identifiers per language, from hard and typical repositories,
  are for finding the kinds of failure, and the sample is widened before a language is called
  first class. Where a language server's answer is itself in doubt, a person decides.
- **Measure references and, when available, go to implementation separately.** Neither
  has an accuracy threshold yet.

A language that misses the bar is not listed as first class. It still gets tier 0, and its results
are labelled as best matches more often. The UI does not push the optional tiers. The most it does is the
small offer described under [Using what is already there](#using-what-is-already-there).
