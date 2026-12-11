# Code intelligence

This document covers how the daemon reads code, computes diffs, highlights syntax and answers
"where is this defined?" without a checkout, a build or a language server.

## The problem with the usual approach

In an editor, go-to-definition comes from a language server. A language server needs the files on
disk, usually needs the project to build, and analyses one version of the code at a time. To
navigate a diff you would have to check out the head commit in a working tree, install dependencies,
wait for the server to index, and still have nothing for the base side. That is slow and it is a lot
of setup for a review.

Review has a property that editing does not: the code is frozen. Both commits are immutable. That
makes a different approach possible.

## Reading git without a checkout

The daemon opens the repository's object database and reads file contents by id. It never touches
the working tree or the index, so it does not disturb an agent that is working in the same
repository, and it works on a bare repository or any worktree.

A commit points to a tree, which maps each path to a blob id. A blob id is a hash of the file's
contents. Two consequences follow:

- **A snapshot is just a map from path to blob id.** Listing every file at a commit is cheap and
  needs no file contents.
- **Anything derived from a blob can be cached under its id for good.** Tokens, symbols and scopes
  for a file version are computed once. Base and head usually share almost all of their blobs, and
  so do successive revisions of a review, so most lookups find the work already done.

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

The changed files are ready when `submit_review` returns. The rest of the snapshot is indexed in the
background, nearest files first. Navigation works at once and gets more complete over the next
seconds. The UI shows when indexing is still running.

## Diff

- **Files.** A tree-to-tree diff with rename detection gives the list of added, removed, modified
  and renamed files.
- **Lines.** Each changed pair of blobs is diffed with the histogram algorithm, which gives readable
  hunks for code.
- **Words.** Inside a changed line, a second pass marks the words that changed.
- **Noise.** Whitespace-only changes can be hidden with a toggle. Generated files, lock files and
  binaries are detected (by `.gitattributes`, by name and by content) and collapsed by default.

The daemon turns this into **rows** for the viewer. A row is a context line, an added line or a
removed line, with its line number on each side. The default view is the whole head file with
removed lines interleaved. "Changes only" filters the same rows to hunks with context. Split view
pairs the same rows into two columns. One row model serves all three views, so switching between
them is instant.

Later: detecting moved blocks, so that code that moved without changing is shown as a move and not
as a deletion plus an addition.

## Syntax highlighting

The daemon parses each blob with tree-sitter and runs the grammar's highlight query. The result is a
compact list of tokens per line, cached by blob id and grammar version. The client applies the
tokens as it draws rows. It never parses.

The same parse tree also yields:

- **Folding ranges**, used to collapse unchanged functions.
- **An outline** of the file.
- **A changed-symbol outline.** Both sides are parsed, so the daemon can say which functions, types
  and methods a change touched. The UI shows this per file, and agents can point an item at a symbol
  instead of at line numbers.

A file in a language with no grammar is shown as plain text.

## Go to definition, in tiers

```mermaid
flowchart TB
    click1["You invoke go-to-definition on a name"] --> q1{"Precise index or language server<br/>available for this snapshot?"}
    q1 -->|"yes"| p1["Use it<br/>result marked precise"]
    q1 -->|"no"| s1{"Bound in an enclosing scope<br/>in this file?"}
    s1 -->|"yes"| r1["Jump<br/>exact"]
    s1 -->|"no"| s2{"Defined at the top level<br/>of this file?"}
    s2 -->|"yes"| r1
    s2 -->|"no"| s3{"Imported?<br/>Resolve the import to a file<br/>in the snapshot"}
    s3 -->|"resolved"| r2["Jump to the definition in that file"]
    s3 -->|"not resolved"| s4["Look the name up in the whole snapshot<br/>filter by language and kind, rank by proximity"]
    s4 --> q2{"How many candidates?"}
    q2 -->|"one"| r2
    q2 -->|"several"| r3["Show a ranked list<br/>do not guess"]
    q2 -->|"none"| r4["Say so; offer text search"]
```

### Tier 0: the parser

Always on, no setup, works on both the base and the head side.

For each blob the daemon extracts, with tree-sitter queries:

- **definitions**: name, kind (function, method, type, constant, module, field), range, enclosing
  container, and the signature line;
- **scopes and local bindings**: parameters, local variables, and where each is visible;
- **imports**: which names come from which module path;
- **type relations**: which types implement, extend or inherit from which (an `impl Trait for
  Type`, a class that `implements` or `extends`);
- **references**: identifier occurrences, with a syntactic role where the grammar gives one (call,
  type position, field access).

Resolution follows the steps in the diagram. Each step is narrower and more certain than the next:

1. **Local binding.** The name is a parameter or local variable in an enclosing scope. This is
   exact.
2. **Same file.** The name is defined at the top level of the file.
3. **Import.** The file imports the name. A per-language resolver maps the module path to a file in
   the snapshot (Rust's module tree and `use` paths, TypeScript's relative imports and path aliases,
   Python packages, Go package directories, Zig's `@import`, C and C++ includes) and finds the
   definition there.
4. **Name lookup.** The name is looked up across the whole snapshot. Candidates are filtered by
   language and by kind (a call wants a function or method, a type position wants a type) and ranked
   by proximity: same directory, same package or crate, files in the diff.

The name index maps a name to the blobs that define it. Asking "where is `load` defined at this
commit" intersects that list with the snapshot's set of blob ids. Nothing is rebuilt per commit.

**What this tier gets right.** Local variables, functions and types with distinct names, anything
reached through an explicit import. In typical code that is most of what a reviewer clicks on.

**What it cannot know.** It has no types. For `x.load()` it cannot tell which of several `load`
methods is meant, so it shows all of them, ranked. It does not see definitions generated by macros
or build steps. It follows simple re-exports but not long chains of them. It does not see inside
dependencies that are not in the repository.

**How ambiguity is shown.** When there is more than one candidate, the UI shows a list with each
candidate's signature and path, best guess first, and you choose. A wrong jump made silently is
worse than a short list, because it costs trust in every later jump. Each result carries a badge
saying whether it is exact, precise or a best match.

**Find references** is the same index read the other way: occurrences of a name, filtered the same
way. It is labelled as a syntactic match.

**Go to implementation** uses the type relations. On an interface or trait, it lists the types that
implement it. On a method declared in one, it lists the methods of that name in the implementing
types. On a class, it lists its subclasses. The relations are read from declarations, so types that
satisfy an interface without declaring it (Go, TypeScript's structural typing) are found only by
matching method names, and the results say so.

### Tier 1: an attached index

Optional, precise, and it still needs no build on the reviewing side.

The agent that made the change already has a working tree that builds. It just ran the tests there.
So the agent, or CI, can run an indexer for the head commit and attach the result with the
`attach_index` tool. The proposed format is SCIP, an open index format with indexers for the major
languages (rust-analyzer can emit it, and there are indexers for TypeScript, Python, Go, Java and
C++).

The daemon stores the index against the commit. Where it covers a file, go-to-definition and
find-references are exact, including method calls resolved through types, and hover can show
documentation and inferred types. Where it does not, tier 0 answers.

This moves the expensive part, having a compiled project, to the place where one already exists.

### Tier 2: a live language server

Optional and off by default.

The daemon writes the head snapshot to a directory in its cache (or uses the agent's worktree, if
that worktree is clean and sits at the head commit), starts the language server there, and forwards
definition, reference and hover requests to it.

Costs: a warm-up of seconds to minutes, significant memory, and nothing for the base side. Some
language servers run build scripts and macros from the repository, which means executing code from
the change being reviewed. This tier is therefore enabled per repository, by you.

### Prior art

GitHub's stack graphs took the same starting point: precise navigation from the parse tree alone,
computed per file and combined at query time, with no build. That project was archived in September
2025, so it is not a dependency here. Its per-file, incremental structure is the right shape and is
what the blob-keyed cache gives. Its name-resolution rules per language were costly to write, which
is the reason tier 0 stops at imports plus ranked lookup, and leaves full precision to tier 1.

## Languages

Nothing about a language is configured or installed. The language of each file is detected from its
name, its extension and its first line. The grammars and queries are compiled into the binary. No
compiler, runtime or language server is used: reviewing Java needs no JDK, and reviewing Rust needs
no cargo. See [zero-setup.md](zero-setup.md).

A language is supported at one of three levels:

| Level | What works | What it needs |
| --- | --- | --- |
| **Highlight** | Syntax highlighting, folding | A grammar and a highlight query |
| **Navigate** | Plus outlines, go-to-definition by scope and name lookup, find-references, go-to-implementation | Queries for definitions, scopes and type relations |
| **First class** | Plus import resolution, and a measured accuracy bar | An import resolver, written in Rust, and a place in the benchmark |

Proposed for the first release:

- **First class:** Rust, TypeScript and JavaScript (with JSX), Python, Go, Java.
- **Navigate:** C, C++, C#, Kotlin, Swift, Ruby, PHP, Zig.
- **Highlight:** Markdown, JSON, TOML, YAML, HTML, CSS, SQL, shell and other config and markup
  formats.

Compiling many grammars in makes the binary larger, by an estimated few tens of megabytes. That is
the price of nothing to install, and the first spike measures it.

## Measuring it

Whether tier 0 is good enough is the largest technical risk in the project, so it is tested first,
before any UI exists. See [roadmap.md](roadmap.md#spike-1-navigation-without-a-language-server). In
short: take real diffs from real repositories, sample the identifiers a reviewer would click,
compare tier 0's answer with a language server's answer, and measure speed.

Proposed bar for a first-class language:

| Measure | Bar |
| --- | --- |
| The correct definition is the first result | at least 85% of sampled identifiers defined in the repository |
| The correct definition is in the first five | at least 95% |
| A wrong single-result jump (no list shown) | under 2% |
| Lookup time with a warm index | under 30 ms at the 95th percentile |

A language that misses the bar is not listed as first class. It still gets tier 0, and its results
are labelled as best matches more often. The UI does not push the optional tiers: they are there for
people who look for them.
