# Offline reference

Point at `sum(prices)` or select `sum` with the arrow keys. The reader shows
`sum(iterable, /, start=0)`, what it returns and the bundled version. Press
`v` for a read-only excerpt or `g` for the whole implementation. **Open source**
expands the excerpt. **Back**, Escape or Alt+Left returns to the same code.
These four definitions have source in CPython 3.14.10.

| Name | File and first line |
| --- | --- |
| `sum` | [Python/bltinmodule.c, 2792](https://github.com/python/cpython/blob/v3.14.10/Python/bltinmodule.c#L2792) |
| `len` | [Python/bltinmodule.c, 1914](https://github.com/python/cpython/blob/v3.14.10/Python/bltinmodule.c#L1914) |
| `statistics.mean` | [Lib/statistics.py, 158](https://github.com/python/cpython/blob/v3.14.10/Lib/statistics.py#L158) |
| `statistics.median` | [Lib/statistics.py, 327](https://github.com/python/cpython/blob/v3.14.10/Lib/statistics.py#L327) |

The card and the source dialog use the viewer’s syntax colors for the bundled
signature. The desktop and browser read the same local assets. The descriptions load with
the viewer. Only opening source loads the corresponding file from the daemon.
The dialog leaves the snapshot, location history, annotations and comparison
side alone. Where used still searches the snapshot. For other documented
names, following the link shows the usual outside message.

## Coverage and sources

The version describes the bundled reference. The reader never checks the
project’s runtime or executes its code. The short descriptions are original
summaries. Signatures show common forms, sometimes with square brackets for
optional arguments. They do not enumerate every overload.

| Reference | Coverage and upstream material |
| --- | --- |
| CPython 3.14.10 | All 71 entries under [Built-in Functions](https://docs.python.org/3.14/library/functions.html), seven [exception classes](https://docs.python.org/3.14/library/exceptions.html) and two [statistics functions](https://docs.python.org/3.14/library/statistics.html). |
| Go 1.24 | 42 [predeclared identifiers](https://go.dev/ref/spec#Predeclared_identifiers), including functions, types, `nil` and `iota`. |
| Rust 1.95 | 17 [primitive types](https://doc.rust-lang.org/1.95.0/std/index.html#primitives), including integers, floats and `str`, plus [`str::chars`](https://doc.rust-lang.org/1.95.0/std/primitive.str.html#method.chars) and [`Iterator::count`](https://doc.rust-lang.org/1.95.0/std/iter/trait.Iterator.html#method.count) after `chars()`. |
| JavaScript, ECMAScript 2025 | 25 [standard globals](https://262.ecma-international.org/16.0/#sec-global-object) shared by JavaScript, JSX, TypeScript and TSX. |

For example, in `label.chars().count()` with `label: &str`, point at either
method to read its signature and description. Each `char` is one Unicode
scalar value. The letter `e` followed by a combining acute accent counts as
two, even when displayed as one character. The Rust cards have no source
view.

## Binding limits

The resolver supplies a catalog key with an outside answer on the relevant
side. Local declarations, parameters, imports and existing lists of candidate
definitions take precedence. A namesake elsewhere in the snapshot can still
produce a list instead of documentation. No key comes from highlighting,
the filename, an import preview or the text under the pointer.

In Rust, the parser recognizes ordinary and raw string literals and simple
locals initialized from them. A parameter or local can also have an explicit
type of `&str`, `String` or `&String`, including mutable borrows and explicit
lifetimes. Both calls take no arguments. The card for `count()` requires a
direct call to `chars()` with its own reference on the same side. Line
breaks, comments and grouping parentheses can separate the calls. The parser
doesn’t infer types through aliases, fields, constructors, iterator variables
or adapters.

The resolver follows the visible binding, including shadowing by patterns
and closures. If the file spells the same Rust identifier in different
Unicode forms that normalize to the same name, the reader withholds method
cards for that receiver. This includes a shadowing name whose raw or
Unicode spelling exceeds the 512-byte indexing limit. The reader compares
the spellings during parsing and keeps only the indexed names.

A conflicting type, method or import can also suppress a card. Imports
can bring competing traits into scope, including
imports through a project module or crate alias named `std`, `core` or
`alloc`. In that case the reader withholds `count` and also `chars` on owned or
borrowed `String` and on `&mut str`. A reference to the primitive `str`
still has its own `chars` method.

The reader checks each snapshot separately, even when the file containing
the call is identical on both sides. A crate that declares modules can
introduce a library alias with `extern crate` in another file. In Rust
2015, a child’s `use core::fmt::Write` can also refer to an import or
module at the crate root, including a glob or a raw name like `r#core`.
The reader allows for that possibility unless the enclosing package and
its targets specify Rust 2018 or later. An inherited edition or a crate
root outside the package directory can therefore cost a card.

The reader checks dependency names in enclosing `Cargo.toml` files,
including renames, inherited dependencies and target-specific tables.
A package’s binaries and sibling packages can use its library by the
`[lib]` name, which defaults to the package name. Cargo can discover an
ignored `src/lib.rs`, so the reader allows for that default even when
the source is missing. Setting `autolib = false` disables discovery.
An explicit `[lib]` still counts. A library target named
`std`, `core` or `alloc` makes imports through that name uncertain across
the snapshot. This can hide a card in an unrelated package.

A Cargo library or dependency named `std` can replace the prelude that
Rust imports automatically. A crate with `#![no_std]` gets its prelude
from `core` instead. The reader checks for that attribute in the file and
in possible crate roots, including conditional `cfg_attr` declarations.
An alias in Rust source alone doesn’t replace the prelude.

Rust allows whitespace and ordinary comments between `#!` and `[`.
The reader recognizes `#! [no_std]` and keeps reading any items on that
line. For example, in `#! [allow(dead_code)] use shop::Ticket as str;`,
the import can also hide the primitive in a file included later. A script
line such as `#!/usr/bin/env rust-script` stays a shebang.

A replacement prelude can supply its own `str`, `String` or competing
trait without a `use` in the file you’re reading. The reader then withholds
primitive type cards and both method cards for an explicitly typed string.
A string literal or a local inferred from one keeps its inherent `chars`
method, but `count` can still refer to another trait. These checks can
hide genuine cards when the library simply re-exports the standard prelude.

A module with `#[path]` or a target outside the package, including a
build script under the older `[project]` header, can use source from
another directory. The reader then treats matching dependencies as
possible overrides across the snapshot.

For a literal `include!("../receipt.rs")`, the reader checks the saved
source relative to the caller. Braces and pipes in comments or in the
path leave the caller’s imports in scope. The reader decodes escapes in
ordinary strings, including separators in Unicode escapes such as
`"rece\u{6_9}pt.rs"`.
Raw strings keep their spelling. An included file can introduce items into
the enclosing scope. For example, a file containing only
`use support::Ticket as str` can hide the primitive type and both methods
in the caller or a sibling inclusion, in either order. A competing trait
can hide `count` while leaving the inherent `chars` on `&str` available.
The reader collects these items through nested inclusions before applying
the caller’s bindings. Imports in a separate function or module stay there.
If several callers include one file, a conflict in any caller can hide a
card in that file. Each side uses its own saved names and bindings.

More than one package can build the same file. A nearer `Cargo.toml`
doesn’t rule out a target of an outer package. The reader checks explicit
and conventional targets, then the files they select through modules and
literal includes. The crate’s prelude and possible library aliases follow
these paths across package boundaries. For example, if an included file
declares `mod receipt;`, the alias `extern crate self as core` at the crate
root can change how `receipt.rs` resolves `use core::fmt::Write` in another
directory. Ordinary imports stay in their module. Other files in an
independent nested package keep their own scope.

A manifest can declare a target without giving its path, even with
automatic discovery off. For a binary named `archive`, the reader checks
`src/bin/archive.rs` and `src/bin/archive/main.rs`. Examples, tests and
benchmarks use the same layouts under `examples`, `tests` and `benches`.
An explicit `[lib]` defaults to `src/lib.rs`, and `build = true` selects
`build.rs`. If no saved source accounts for a declared target, it can
hide cards just like a missing explicit path. A target in a different
category or with a different name doesn’t account for it.

A package’s `default-run` also names a required binary. The reader checks
for that program even without a `[[bin]]` entry. A file explicitly used by
a different binary doesn’t also count as the default program.

A binary named after the package can also use `src/main.rs`. Cargo can
prefer that file in a Rust 2015 package even when a matching binary is
visible under `src/bin`. If the package edition is 2015 or unknown, a
missing `src/main.rs` can therefore hide genuine cards for that binary.
When both layouts match, older packages can fall back to another file,
so the reader treats the root as uncertain. An explicit path takes
precedence.

For `mod receipt;` the reader checks both `receipt.rs` and
`receipt/mod.rs`. When `receipt.rs` is also a crate root, its children
can be beside the file or under `receipt/`. Finding a file in one place
doesn’t rule out a missing caller in the other.

The reader normalizes module identifiers to Unicode NFC.
For example, `mod K;` uses the name `K`. Literal paths keep their exact
value. Both `#[path]` before an inline module and `#![path]` inside it
can set the directory for its children. For `cfg_attr` the reader checks
the alternatives, including the default name.

Literal includes, explicit Cargo targets and literal `#[path]` modules
can select files with other suffixes. The reader checks their imports and
module declarations without adding Rust navigation targets. For a link
it reads the saved link text and matches relative names in the snapshot.
A linked file’s own includes use its location at the link. A missing
inclusion leaves its scope uncertain in the caller. The missing source
or an unreadable entry point can itself include other files in the
caller’s package or in the package named by the missing path, so cards
there may also be hidden.
This includes a missing module in a selected source and a directory
behind a link or submodule where Cargo looks for targets or Rust looks
for a declared module. A known caller can keep cards outside the block
with the missing include. That exception applies only to the caller and
only when there’s no other reason for uncertainty. The reader doesn’t
expand macros or evaluate computed paths.

Each side checks up to 128 extra sources and 4 MiB in total, with at
most 1 MiB per file. It budgets 1 MiB for saved link text and overhead,
4 KiB per path and 40 link steps per lookup. It examines up to 16 MiB
of path and link spellings in all and counts at most 131,072 source
names, bindings, scopes and include or module paths together. The reader
budgets 16 MiB per side for declared target paths and their estimated
storage overhead. Generating module paths through conditional directories
has a separate limit of 16 MiB per file, counting each prefix and 32 bytes
of overhead per choice.

Exhausting any of these totals leaves Rust preludes uncertain across
the side. The same applies if the reader can’t read a needed link’s text
or parse a selected saved source, for example because a line exceeds
16 KiB. That source could include a file in any other package. Ordinary
navigation stays available.

A symlink or Git submodule can conceal a directory. A module there can
refer back to a file in another package. When a link could be a module
directory, the reader considers library overrides from anywhere on that
side, including Rust 2015 imports. An unrelated link can consequently
hide a genuine card when another package declares the same library name.

A linked Rust file or a link where Cargo discovers targets, such as
`src` or `src/bin`, can hide an entire crate root, including `#![no_std]`.
Cargo can also select a source such as `src/main.entry` that the reader
does not index as Rust. These cases and explicit targets outside the
saved Rust sources make all three import roots uncertain on that side.
Calls without those imports can still qualify when the reader can
account for the prelude and inclusions.

For a linked target directory, the reader checks saved names as they
appear under the link and counts them toward the same 16 MiB path limit.
Under `src/bin`, `examples`, `tests` and `benches`, both `name.rs` and
`name/main.rs` can be targets. Finding one doesn’t rule out a missing
module in another.

The reader also checks that it can see the manifest of each local package
named in a saved `Cargo.toml`. This includes workspace roots and members,
path dependencies (including inherited, renamed, target, build and
development dependencies) and local `[patch]` and `[replace]` entries.
Paths are relative to the manifest that declares them. The reader also
checks local `[patch]` entries and `paths` overrides in saved
`.cargo/config.toml` and `.cargo/config` files, relative to the directory
containing `.cargo`. An unrelated directory link or a path that appears
only in workspace exclusions or project metadata doesn’t name a package.

The reader checks [included Cargo configurations](https://doc.rust-lang.org/cargo/reference/config.html#include)
relative to the file that names them, including nested lists and
`{ path = "...", optional = true }` entries. It checks up to 128 included
configurations and 4 MiB per side, at most 1 MiB each. A missing, linked
or unreadable include, an uncertain override directory or exceeding a
limit can hide the provider. A [source replacement](https://doc.rust-lang.org/cargo/reference/source-replacement.html)
can also select a local registry or a vendored package whose library
name differs from its dependency name. A saved directory listing can’t
establish which version Cargo selected.

The reader withholds affected cards in packages with dependencies that
could use these redirects. A build’s settings apply to workspace members
and local dependencies, including packages reached through `[patch]`,
`[replace]` or `paths` and their own dependencies. A member can inherit
settings from a parent directory and use patches from a workspace
in another directory named by `package.workspace`. A package named
directly in `members` still belongs to the workspace when `exclude`
lists its directory or an ancestor. For wildcard matches and path
dependencies the reader checks excluded directory prefixes. An exclusion
containing `..` can’t rule out a member in a sibling directory.
An override alone doesn’t establish workspace membership. If there’s no
visible package for the settings, the reader treats their directory as
uncertain. If an unread settings file could name a local provider
anywhere, the reader also checks other packages with dependencies
that could be redirected.
This can hide genuine cards in an unrelated package. Source replacement
alone doesn’t redirect a path dependency. An included `paths` override
can. A package without relevant dependencies and an independent sibling
can keep their ordinary cards.

An unread manifest can name a library used by a sibling, or select a
binary anywhere in the snapshot. Even if a consumer renames a dependency,
that dependency’s own binary can use its library as `std` or `core`. The
reader therefore treats both the prelude and all three import roots as
uncertain across that side if a required manifest is missing, a manifest
or saved Cargo configuration is linked, over 1 MiB or unreadable as TOML,
or a package path is absolute, crosses a link or leads outside the snapshot.
A link in place of the `.cargo` directory can hide either configuration file.

Inherited dependencies, package fields and lint settings can reveal a
missing workspace. The reader checks that the nearest saved workspace
or the one named by `package.workspace` includes the package and supplies
each inherited entry. It checks listed members, their local path
dependencies and exclusions. An unrelated ancestor workspace can’t
account for missing entries, even if it declares a dependency of the
same name. Unresolved inheritance has the same effect as a missing manifest.

For workspace patterns such as `crates/*`, the reader checks the matching
directories in the saved tree. It handles one `*` in the last component
and examines at most twice the number of saved entries across all patterns.
More complex patterns, no visible match or reaching that limit before the
check is complete can hide genuine cards. The reader can’t infer unlisted
packages that left no trace in the snapshot. It never runs Cargo, follows
a filesystem link or opens a submodule.

In TypeScript and TSX, exported names can hide a built-in in another
block of the same namespace in the same file, including dotted and nested
namespaces. A `declare namespace` block exports its members implicitly
unless it has an export list. With a list, only explicitly exported names
are shared, under their exported aliases. Private names stay in their
block. This check only withholds the card. It adds no navigation target.

In JavaScript and TypeScript, `export { own as Math }` and
`export * as Math from './tools'` publish a name. The same applies to
`export as namespace Math` in a TypeScript declaration file. The exported
name gets no built-in card. A separate `Math.max()` in that file can still
refer to the global.

The two Python library entries require a direct absolute import, including
`import statistics as stats` and `from statistics import median as middle`.
A method like `table.sum()` has no built-in fallback. Competing or conditional
imports, a potential local statistics module or package, or a visible write to
the member can rule out a library link. Writes include unpacking targets in
a `with` statement. A dotted import like `import pkg.sub` can resolve
`pkg.sub.total()` but leaves `pkg.total()` to the usual candidate search.

Python type aliases and Python and Go type parameters can hide a catalog
entry in their scope. An update like `total += 1` still counts as a use of
the existing binding in Python. The parser is conservative. For
example, a wildcard import or syntax error can suppress cards throughout a
file, and an incomplete index suppresses references across that side.
Dynamic imports, indirect mutations, runtime search paths, third-party
packages and arbitrary receiver types are beyond this syntax-based lookup.

## Updating the reference

1. Edit [the catalog](../client/src/reference/catalog.txt). Each line holds
   a unique family-qualified key, a display form and a summary separated by
   vertical bars. Both the resolver and the viewer read this inventory.
   Update the [version and source table](../client/src/reference/index.ts),
   navigation fixtures, counts and this document together.
2. For a CPython update, obtain and verify the upstream release tree separately.
   Review the implementation ranges, copyright and license. Update the three
   SHA-256 pins in [the generator](../scripts/python-reference.py), the source
   checks in [the tests](../client/tests/reference.test.js) and the attribution
   in [the notices generator](../scripts/notices.mjs).
3. From the repository root run
   `python3 scripts/python-reference.py /path/to/cpython` with Pygments 2.21.0.
   This maintenance step reads the two source files and LICENSE as data. Commit
   the generated syntax runs and [complete license](../scripts/licenses/cpython).
   The tests reconstruct the source byte for byte, including final line breaks.
4. Run `make build test lint notices desktop-test acceptance`. Check the four
   highlighted definitions and both layouts. The ordinary build and installed
   app use the checked-in data without Python, Pygments or a source download.
   The installed third-party notices include the CPython license and describe
   the presentation changes.
