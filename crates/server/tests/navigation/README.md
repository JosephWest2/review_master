# Navigation fixtures

Each fixture is ordinary source code that shows one case the parser and index
exist for, with the answer the reader should get written beside each use.
`make test` runs every fixture through the same index build and lookup the
daemon uses (`Blobs::build` and `Index::lookup`), from
`crates/server/tests/navigation_fixtures.rs`.

Entry ids come from the language support list, `docs/parser-support.md`.

## Where fixtures go

A fixture is either one file or one directory inside a language directory:

- `c/goto-labels.c` is a snapshot holding that one file.
- `rust/crate-root-of-binaries/` is a snapshot holding everything in that
  directory, at the same relative paths, including `Cargo.toml`.

Each fixture is indexed on its own, so names in one fixture never compete with
names in another. A file whose text says `skip: <limit>` must be skipped
for that limit; no other file may be. To add a fixture, add a file or a directory. No Rust code
changes.

The runner also rebuilds a fixture with `skipped` in its name with each of its
files skipped in turn, including package metadata. At every identifier, even without a caret,
a changed definition or use list must carry its own incomplete mark. A changed
jump or a marked outside answer fails. Append `; marked without part.cs` or
`; clear without part.cs` to a use marker to check the mark even if the answer
stays the same. The comparison restores deliberately skipped files by
removing their skip markers and long padding lines.

## Markers

A marker is a comment line of its own, under a line of code. The caret `^`
points at a column of the nearest code line above it. Several markers can sit
under the same line.

```c
// entry: c.def.callback-parameters-in-c
int count;
//  ^ def global

int run(int (*cb)(int count)) {
    //                ^ def callback-param
    return count;
    //     ^ jump global; known failure: gets jump callback-param
}
```

- `entry: <id>` names the support-list entry the file tests. Every file with
  a marked use has one.
- Every caret sits on a letter, digit or `_` of a word. A caret on a space
  or a symbol is an error, and so is a marker in a file whose language the
  index does not read.
- `^ def <label>` gives a name to the declaration at the caret. Labels are
  shared by all files of a fixture.

A marked use says what the reader should get:

| Marker | The reader gets |
| --- | --- |
| `^ jump <label>` | a jump to that declaration |
| `^ jump <file>` | a jump to that file of the fixture itself: an empty span at line 1, column 1, which no declaration can have |
| `^ jump <file>:<line>` | a jump to that line, as to the import a Go package name leads to |
| `^ list <label>, <label>` | a list that contains at least these candidates |
| `^ list` | any list (only after `gets`: a right answer names its candidates) |
| `^ outside` | an answer that the definition is outside this repository, or a language built-in |
| `^ nothing` | no answer: the name is a link, but leads nowhere |
| `^ plain text` | not a link at all, although the caret is on a word. It must be the marker's only answer: not joined with `or`, and not in a known failure |

Join answers with `or` only when each of them is right, as in
`^ outside or nothing` for a built-in that has no card. Never add `or nothing`
or `or list` to tolerate today's answer: that is a known failure.

## Right answers and known failures

The answer before any `;` is always the right answer. A marker has one of two
forms:

| Form | Meaning |
| --- | --- |
| `^ <answer>` | The reader gets the right answer today. A `list` or `nothing` written this way is the intended answer, as for an entry whose status is List by design or Limit. |
| `^ <answer>; known failure: gets <today>` | The right answer is known and the reader does not get it today. `<today>` records what the reader gets instead. This covers every Gap, to fix and Wrong, to fix. |

So a gap is never written as an unmarked `list` or `nothing`. When the reader
gets nothing, or a list, where the right answer is a jump, write the jump and
record the list or nothing after it:

```
^ jump global; known failure: gets jump callback-param
^ jump free-label; known failure: gets nothing
^ jump fromEnv; known failure: gets list fromEnv
```

Record today's answer as exactly as a right answer would be written, naming a
list's candidates. The suite passes while the reader gets the recorded answer,
and prints every known failure. It fails when the answer becomes right, saying
the mark can go, and when the answer changes to something else. A fix removes
the mark.

Put a control beside each known failure: the same construct in a form that
gives the right answer, or no wrong one. It shows that the fixture fails for
the reason it names. A control that gets no wrong answer but not the right one
either is itself a known failure, usually `gets nothing`.

One position cannot take this form yet. A Go `goto` label is plain text today,
and the label's declaration is not a name, so no `def` marker can point at
the right answer and `plain text` is not accepted after `gets`.
`go/goto-labels.go` marks the use `^ plain text` and says in its header that
the right answer is a jump.

## Writing a fixture

- Indent with spaces. The caret's column counts bytes, so a tab before it
  would point somewhere else.
- A caret cannot reach a column taken by the comment opener. Indent the code
  or move the use further along the line.
- A marker comment directly above a declaration may be read as its
  documentation. This does not change where a use jumps.
- Run only some fixtures with
  `cargo test -p rvw-server --test navigation_fixtures -- <part of a path>`.

## Comparing two builds on real code

A fixture shows the case a change set out to fix, not what else it moved.
Before review, and again in review, dump every answer for a real source tree
with the build on `main` and with the branch, and compare the two:

```sh
make client
cargo run --release -p rvw-server --example navigation-answers -- <tree> main.txt
# check out the branch, then
cargo run --release -p rvw-server --example navigation-answers -- <tree> branch.txt
diff main.txt branch.txt
```

A branch that forked before the example existed does not have it. Merge
`main` into a scratch copy of the branch and dump from that.

Use any tree on disk with code in the languages the change touches; none is
kept in the repository. Run it in the isolated environment `AGENTS.md`
describes. Each line is one name: `path:line:column`, the name, and the
answer the reader gets on following it: `jump <badge> <target>`,
`list <badge> <targets>` (in the order the reader sees them, `and more` when
cut short), `outside <place> <reference> <statement>`, `nothing` or
`name only`. `in a page <answer>` follows where the links of the whole file
give something else, and `incomplete` where a skipped file could change the
answer. Positions are relative to the tree. Abseil (822 indexed files,
about 420,000 names) gives a 75 MB file in about 2 s.

The example parses with no time limit, so a busy machine does not change its
output. The first lines say whether the answers are complete and name each
skipped file with the limit that skipped it. A skipped file can change answers through
an intermediate type, alias or path, so the command exits with status 2.
Remove the skipped files from the tree before comparing.

Read every changed line and decide whether it got better or worse; the
command does not judge. An answer that was right, or a list, on `main` and is
wrong on the branch is a blocker under the merge rule in `AGENTS.md`, even
when every fixture passes.
