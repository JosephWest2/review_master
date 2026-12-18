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
names in another. To add a fixture, add a file or a directory. No Rust code
changes.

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
| `^ jump <file>` | a jump to that file of the fixture itself, at a place that is not a name; a declaration inside the file does not count |
| `^ list <label>, <label>` | a list that contains at least these candidates |
| `^ list` | any list (only after `gets`: a right answer names its candidates) |
| `^ outside` | an answer that the definition is outside this repository, or a language built-in |
| `^ nothing` | no answer: the name is a link, but leads nowhere |
| `^ plain text` | not a link at all, although the caret is on a word. It must be the marker's only answer: not joined with `or`, and not in a known failure |

Join answers with `or` when more than one is right, as in
`^ jump prop or nothing`.

## Known failures

When the reader gets a wrong answer today, the marker still states the right
answer, and then records what the reader gets:

```
^ jump global; known failure: gets jump callback-param
```

The suite passes while the reader gets the recorded answer, and prints every
known failure. It fails when the answer becomes right, saying the mark can go,
and when the answer changes to something else.

Put a control beside each known failure: the same construct in a form that
gives the right answer, or no wrong one. It shows that the fixture fails for
the reason it names.

## Writing a fixture

- Indent with spaces. The caret's column counts bytes, so a tab before it
  would point somewhere else.
- A caret cannot reach a column taken by the comment opener. Indent the code
  or move the use further along the line.
- A marker comment directly above a declaration may be read as its
  documentation. This does not change where a use jumps.
- Run only some fixtures with
  `cargo test -p rvw-server --test navigation_fixtures -- <part of a path>`.
