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
| Rust 1.95 | 17 [primitive types](https://doc.rust-lang.org/1.95.0/std/index.html#primitives), including integers, floats and `str`. |
| JavaScript, ECMAScript 2025 | 25 [standard globals](https://262.ecma-international.org/16.0/#sec-global-object) shared by JavaScript, JSX, TypeScript and TSX. |

## Binding limits

The resolver supplies a catalog key with an outside answer on the relevant
side. Local declarations, parameters, imports and existing lists of candidate
definitions take precedence. A namesake elsewhere in the snapshot can still
produce a list instead of documentation. No key comes from highlighting,
the filename, an import preview or the text under the pointer.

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

The two library entries require a direct absolute import, including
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
