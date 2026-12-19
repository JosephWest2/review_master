# C

Functions, prototypes, structs, unions and enums with a body, typedefs, enum constants, fields,
macros, global and local variables, parameters and labels are recognised. A forward declaration
(`struct S;`) and names a macro creates are not. A name declared in the same file jumps to its declaration, and so does a name declared
in a header the file includes with quotes. Fields (`p->x`, `s.x`) always give a list, with the
fields of the variable's declared struct first. Enum constants and names declared in files that
are not included also give a list. A prototype with its definition in the same file, and
`typedef struct Foo {…} Foo`, give a list of two.

One answer is wrong: in a `.c` file, a callback parameter's name hides a global of the same name
for the rest of the function. Standard headers such as `<stdio.h>` are not read, macros are not
expanded, and there are no reference cards for the C library.

Everything on this page also holds for C++, except where a row says otherwise. The
[C++ page](cpp.md) adds classes, namespaces, templates and lambdas.

> **Jump**: goes straight to one declaration. **List**: shows the candidates, best first, and the
> reader picks. **Outside answer**: says the name comes from outside the repository. **Card**: a
> reference card for a built-in name. **†**: read from the code, not yet run. The statuses are
> defined on the [index](../parser-support.md#statuses). Where a row has several entries, the
> statuses follow their order.

On this page: [Declarations](#declarations), [Uses](#uses), [Includes and files](#includes-and-files), [Documentation on hover](#documentation-on-hover), [Highlighting](#highlighting).

## Declarations

What is recognised as something you can jump to.

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Function | `int helper(void) { return 1; }` | Yes. A call in the same file jumps to it. | Works | `c.def.top-level-kinds` |
| `static` function and `extern` declaration | `static int helper(void) { … }`, `extern int shared;` | Yes. A use in the same file jumps to it. | Works | `all.def.lexical-scope-jump` |
| Prototype | `int helper(void);` | Yes. With its definition in the same file, a use gives a list of both, not a jump. | Works<br>Gap, to fix | `c.def.top-level-kinds`<br>`c.def.prototype-and-definition-listed` |
| Struct, union or enum with a body | `struct Point { int x; };` `union Value { int i; };` | Yes. `struct Point origin;` and `union Value v;` jump to it. | Works | `c.def.top-level-kinds` |
| Forward declaration | `struct S;` | No. It is a use of `S`, not a declaration. | Works | `c.def.top-level-kinds` |
| Typedef | `typedef int Count;` | Yes. `Count total;` jumps to it. | Works | `c.def.top-level-kinds` |
| Typedef with the same name as its struct | `typedef struct Foo { int x; } Foo;` | Both are declarations, so `Foo` gives a list of two items on the same line. | Gap, to fix | `c.def.typedef-struct-same-name` |
| Enum constant | `enum Color { RED };` | Yes, but every use gives a list, even in the same file. | Gap, to fix | `c.def.enum-constants` |
| Field | `struct P { int x; };` | Yes. Uses give a list (see uses below). | Works | `c.def.top-level-kinds` |
| Nested struct field and bit-field | `struct Outer { struct Inner { int depth; } in; int bits : 3; };` | Yes. `o->in.depth` and `o->bits` give a list of one. | List | `c.mem.member-access-ranked` |
| Constant of an anonymous enum | `enum { MAX_ITEMS = 8 };` | Yes. A use gives a list of one. | Gap, to fix | `c.def.enum-constants` |
| Macro | `#define LIMIT 10`, `#define SQ(x) ((x) * (x))` | Yes. `LIMIT` and `SQ(y)` jump to the `#define` in the same file. A macro parameter inside the body gets nothing. | Works<br>Not supported | `c.def.top-level-kinds`<br>`c.def.macros-not-expanded` |
| Global variable | `int counter;` | Yes. A use in the same file jumps to it. | Works | `all.def.lexical-scope-jump` |
| Local variable | `int count = sizeof(count), next = sizeof(count);` | Yes, from the end of its own declarator, so its own initializer already sees it. | Works | `c.def.declarator-visibility` |
| Parameter | `int twice(int n) { return n * 2; }` | Yes. `n` in the body jumps to the parameter. | Works | `all.def.lexical-scope-jump` |
| Callback parameter | `int count; int run(int (*cb)(int count)) { return count; }` | In a `.c` file the callback's `count` covers the whole function, so the `count` in the body jumps to it instead of the global. In a `.cpp` file it jumps to the global. | Wrong, to fix | `c.def.callback-parameters-in-c` |
| Label | `done: return;` | Yes. `goto done` jumps to it. | Works | `all.def.goto-labels` |
| Declarations in `#ifdef` branches | `#ifdef A void work(){} #else void work(){} #endif` | Every branch is kept, so a use gives a list of both. Build flags are not evaluated. | List | `c.def.ifdef-branches-listed` |
| Names a macro creates | `#define DECLARE(n) int n;` then `DECLARE(counter); counter++;` | No. `counter` gets nothing, or a list of unrelated names spelled the same. † | Not supported | `c.def.macros-not-expanded` |

## Uses

What you get when you point at a name.

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A call to a function in the same file | `helper()` | Jump. | Works | `c.def.top-level-kinds` |
| A name declared in an included header | `#include "dep.h"` then `helper()` | Jump to the declaration in `dep.h`. Only names declared directly in that header count, and the path is relative to the including file. | Works | `c.imp.quoted-include` |
| A name declared in a file that is not included | `helper()` defined in another `.c` file | A list of candidates, even when there is only one. | List | `all.def.ranked-name-lookup` |
| A field through a pointer or a variable | `p->x` with `struct P *p` | Always a list. The fields of the declared struct come first. | List | `c.mem.member-access-ranked` |
| A field in a designated initializer | `struct P p = { .x = 1 };` | A list with the field and every other `x`, never a jump to the field. | List | `c.def.designated-initializer-field` |
| A call through a function pointer variable | `int (*fp)(void) = g; fp();` | Jump to the variable. | Works | `all.def.lexical-scope-jump` |
| A C library name | `#include <stdio.h>` then `printf(...)` | Nothing, or a list of names spelled the same in the repository. Never a card or an outside answer. | Not supported | `c.imp.angle-include-and-system-names` |
| Where used, on any name | `helper` used in `.c` and `.cpp` files | Every use with that spelling across the C and C++ files together. A local only lists its own uses. | Works | `c.ref.name-based-across-c-and-cpp` |

## Includes and files

How files are found and read.

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Quoted include | `#include "dep.h"` | Names declared directly in `dep.h` resolve, relative to the including file. Includes of includes are not followed, and include paths are not read. | Works | `c.imp.quoted-include` |
| Angle-bracket include | `#include <stdio.h>` | Not read. | Not supported | `c.imp.angle-include-and-system-names` |
| File extensions | `.c`, `.h`, `.cpp`, `.cc`, `.cxx`, `.hpp`, `.hh`, `.hxx`, `.ipp`, `.C`, `.H` | Navigation in these files. `.tcc`, `.inl`, `.inc`, `.cppm` and headers with no extension get none. † | Limit | `c.def.file-extensions` |
| A lowercase `.h` header | `inline int f(int x) { … }` in `a.h` | Navigation reads it as C or C++ by its content. | Works | `c.def.header-grammar-choice` |

## Documentation on hover

What the hover card shows for a declaration.

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Doxygen and plain comments above | `//! Reads.` above `int read();` | The comment text. `///`, `//!` and `/*!` count, and so does any plain `//` or `/* */` comment directly above. | Works | `c.doc.doxygen-markers` |
| Several names in one declaration | `int a, b;` | Names on the first line share the comment above. A name on a later line shows only its own comment. | Works | `c.doc.first-line-declarators-share` |
| A typedef with several names | `/// Shared.` `typedef int First,` `*read;` | The comment is shared until a comment or blank line interrupts. | Works | `c.doc.typedef-alias-list` |
| A comment inside a declaration | `/// Outer.` `unsigned` `/// Near.` `long read;` | The nearest comment wins. A blank line inside the declaration gives no text. | To be removed | `c.doc.comments-inside-declaration` |
| A very deeply nested declarator |  | A card without text. | Works | `c.doc.declarator-search-limit` |
| A trailing member comment | `int count; ///< Number of items.` | Not read. The member gets no text. † | Gap, to fix | `c.doc.trailing-member-doc` |
| `clang-format` comments | `// clang-format off` between the doc and `int read();` | Skipped, so the doc above shows. | Works | `c.doc.clang-format-directive` |
| Lint comments | `// NOLINTNEXTLINE(bugprone-x)` above `int read();` | Shown as text, or added to the doc above. † | Limit | `c.doc.nolint-not-skipped` |

## Highlighting

What is coloured.

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| C source | `constexpr int f(){ return 42; }` | Coloured. | Works | `c.hl.upstream-query` |
| A `.h` file with C++ in it | `namespace a { template<class T> class B {}; }` in `x.h` | Always coloured as C, so C++ syntax loses colour, although navigation reads it as C++. † | Gap, to fix | `c.hl.header-uses-c-query` |
