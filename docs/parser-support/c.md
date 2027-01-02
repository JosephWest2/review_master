# C

Functions, prototypes, structs, unions and enums with a body, typedefs, enum constants, fields,
macros, global and local variables, parameters and labels are recognised. A forward declaration
(`struct S;`) and names a macro creates are not. A name declared in the same file jumps to its declaration, and so does a name declared
in a header the file includes with quotes. Fields (`p->x`, `s.x`) always give a list, with the
fields of the variable's declared struct first. Names declared in files that are not included
give a list.

Standard headers such as `<stdio.h>` are not read, macros are not expanded, and there are no
reference cards for the C library.

Everything on this page also holds for C++, except where a row says otherwise. The
[C++ page](cpp.md) adds classes, namespaces, templates and lambdas.

On this page: [Declarations](#declarations), [Uses](#uses), [Includes and files](#includes-and-files), [Documentation on hover](#documentation-on-hover), [Highlighting](#highlighting).

## Declarations

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Function | `int helper(void) { return 1; }` | Yes. A call in the same file jumps to it. | Works | `c.def.top-level-kinds` |
| `static` function and `extern` declaration | `static int helper(void) { … }`, `extern int shared;` | Yes. A use in the same file jumps to it. | Works | `all.def.lexical-scope-jump` |
| Prototype | `int helper(void);` | Yes. With its definition in the same file and the same parameter types (names aside, `()` as `(void)`), a use jumps to the definition, and so does the prototype's own name. In different `#if` arms, in two files, or with other parameter types, as C++ overloads read as C have, they give a list. | Works<br>Works | `c.def.top-level-kinds`<br>`c.def.prototype-and-definition-listed` |
| Struct, union or enum with a body | `struct Point { int x; };` `union Value { int i; };` | Yes. `struct Point origin;` and `union Value v;` jump to it. | Works | `c.def.top-level-kinds` |
| Forward declaration | `struct S;` | No. It is a use of `S`, not a declaration. | Works | `c.def.top-level-kinds` |
| Typedef | `typedef int Count;` | Yes. `Count total;` jumps to it. | Works | `c.def.top-level-kinds` |
| Typedef with the same name as its struct | `typedef struct Foo { int x; } Foo;`, `typedef struct Foo Foo;` | `Foo` and `struct Foo` jump to the struct, union or enum, in the same file or an included header. A typedef to a pointer (`typedef struct Foo *Foo;`) or to another tag gives a list. | Works | `c.def.typedef-struct-same-name` |
| Typedef named like a struct it does not alias | `typedef struct Impl Shape; struct Shape {…};` | `Shape` and `struct Shape` give a list of both, although a bare `Shape` is the typedef and `struct Shape` the struct. | Gap, to fix | `c.def.typedef-other-tag-same-name` [#505](https://github.com/JosephWest2/review_master/issues/505) |
| Enum constant | `enum Color { RED };` | Yes, in the scope around the enum. A use jumps to it in the same file and through an included header; a macro of the same name wins. | Works | `c.def.enum-constants` |
| Field | `struct P { int x; };` | Yes. Uses give a list (see uses below). | Works | `c.def.top-level-kinds` |
| Nested struct field and bit-field | `struct Outer { struct Inner { int depth; } in; int bits : 3; };` | Yes. `o->in.depth` and `o->bits` give a list of one. | List | `c.mem.member-access-ranked` |
| Constant of an anonymous enum | `enum { MAX_ITEMS = 8 };` | Yes. A use jumps to it, as for a named enum. | Works | `c.def.enum-constants` |
| Macro | `#define LIMIT 10`, `#define SQ(x) ((x) * (x))` | Yes. `LIMIT` and `SQ(y)` jump to the `#define` in the same file. A macro parameter inside the body gets nothing. | Works<br>Not supported | `c.def.top-level-kinds`<br>`c.def.macros-not-expanded` |
| Global variable | `int counter;` | Yes. A use in the same file jumps to it. | Works | `all.def.lexical-scope-jump` |
| Local variable | `int count = sizeof(count), next = sizeof(count);` | Yes, from the end of its own declarator, so its own initializer already sees it. | Works | `c.def.declarator-visibility` |
| Parameter | `int twice(int n) { return n * 2; }` | Yes. `n` in the body jumps to the parameter. | Works | `all.def.lexical-scope-jump` |
| Callback parameter | `int count; int run(int (*cb)(int count)) { return count; }` | The callback's `count` belongs to the callback, so the `count` in the body jumps to the global. With a parameter of the same name after the callback (`void each(void (*cb)(int count), int count)`), `count` in the body jumps to that parameter. In a function the parser cannot read cleanly, usually because of an unexpanded macro or an `#ifdef` inside an `else if` chain, or one whose body declares, directly and without an initialiser, a single local function pointer with a return type the parser does not know (`RET (*f)(T *x);`), the callback's names still cover the whole function. | Works | `c.def.callback-parameters-in-c` |
| Declarations in `#ifdef` branches | `#ifdef A void work(){} #else void work(){} #endif` | Every branch is kept, so a use gives a list of both. Build flags are not evaluated. | List | `c.def.ifdef-branches-listed` |
| Names a macro creates | `#define DECLARE(n) int n;` then `DECLARE(counter); counter++;` | No. `counter` gets nothing, or a list of unrelated names spelled the same. † | Not supported | `c.def.macros-not-expanded` |

## Uses

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A name declared in an included header | `#include "dep.h"` then `helper()` | Jump to the declaration in `dep.h`. Only names declared directly in that header count, and the path is relative to the including file. | Works | `c.imp.quoted-include` |
| A name declared in a file that is not included | `helper()` defined in another `.c` file | A list of candidates, even when there is only one. | List | `all.def.ranked-name-lookup` |
| A field through a pointer or a variable | `p->x` with `struct P *p` | Always a list. The fields of the declared struct come first. | List | `c.mem.member-access-ranked` |
| A field in a designated initializer | `struct P p = { .x = 1 };` | A list with the field and every other `x`, never a jump to the field. | List | `c.def.designated-initializer-field` |
| A call through a function pointer variable | `int (*fp)(void) = g; fp();` | Jump to the variable. | Works | `all.def.lexical-scope-jump` |
| A function's own name, shared by a parameter | `static int keep_alive(int keep_alive, int body_type)` | Never the parameter: what the function's name gives without one, usually a jump to the function. | Works | `c.def.declaration-name-vs-variable` |
| A C library name | `#include <stdio.h>` then `printf(...)` | Nothing, or a list of names spelled the same in the repository. Never a card or an outside answer. | Not supported | `c.imp.angle-include-and-system-names` |
| Where used, on any name | `helper` used in `.c` and `.cpp` files | Every use with that spelling across the C and C++ files together. A local only lists its own uses. | Works | `c.ref.name-based-across-c-and-cpp` |

## Includes and files

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Quoted include | `#include "dep.h"` | Names declared directly in `dep.h` resolve, relative to the including file. Includes of includes are not followed, and include paths are not read. | Works | `c.imp.quoted-include` |
| Angle-bracket include | `#include <stdio.h>` | Not read. | Not supported | `c.imp.angle-include-and-system-names` |
| File extensions | `.c`, `.h`, `.cpp`, `.cc`, `.cxx`, `.hpp`, `.hh`, `.hxx`, `.ipp`, `.C`, `.H` | Navigation in these files. Other C++ file types are on the [C++ page](cpp.md#highlighting-and-files). | Works | `c.def.file-extensions` |
| A lowercase `.h` header | `inline int f(int x) { … }` in `a.h` | Navigation reads it as C or C++ by its content. | Works | `c.def.header-grammar-choice` |

## Documentation on hover

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Doxygen and plain comments above | `//! Reads.` above `int read();` | The comment text. `///`, `//!` and `/*!` count, and so does any plain `//` or `/* */` comment directly above. | Works | `c.doc.doxygen-markers` |
| Several names in one declaration | `int a, b;` | Names on the first line share the comment above. A name on a later line shows only its own comment. | Works | `c.doc.first-line-declarators-share` |
| A typedef with several names | `/// Shared.` `typedef int First,` `*read;` | The comment is shared until a comment or blank line interrupts. | Works | `c.doc.typedef-alias-list` |
| A comment inside a declaration | `BEGIN_DECLS` `/// Reads.` `static int read(void);` | A comment on lines of its own is the text: a macro without a semicolon joins it to the declaration below. A blank line inside ends the text. One beside other code, such as `static /* inline */ int read(void);`, is left out, and the comment above shows. | Works | `c.doc.comments-inside-declaration` |
| A very deeply nested declarator |  | A card without text. | Works | `c.doc.declarator-search-limit` |
| A trailing member comment | `int count; ///< Number of items.` | Not read. The member gets no text. † | Gap, to fix | `c.doc.trailing-member-doc` [#312](https://github.com/JosephWest2/review_master/issues/312) |
| `clang-format` comments | `// clang-format off` between the doc and `int read();` | Skipped, so the doc above shows. | Works | `c.doc.clang-format-directive` |
| Lint comments | `// NOLINTNEXTLINE(bugprone-x)` above `int read();` | Shown as text, or added to the doc above. † | Limit | `c.doc.nolint-not-skipped` |

## Highlighting

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| C source | `constexpr int f(){ return 42; }` | Coloured. | Works | `c.hl.upstream-query` |
| A `.h` file with C++ in it | `namespace a { template<class T> class B {}; }` in `x.h` | Coloured and labelled as the language navigation reads it as. A very large C++ header can show as C until the index has read it and it is loaded again. It stays C if the index leaves it out. | Works | `c.hl.header-uses-c-query` |
