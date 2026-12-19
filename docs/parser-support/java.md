# Java

Classes, interfaces, enums, methods, fields, locals, parameters, lambda parameters, catch
parameters, try resources and pattern variables are recognised. A bare name or `this.x` inside a
class jumps to its member, and overloads give a list. A class in the same package, or one that a
single-type or wildcard import names, jumps from any file.

A method call on any other receiver is a list. When the variable has a declared type
(`View v`, `View w = new View()`), that class's methods come first. With `var`, they do not.
Inherited members and nested types also give a list. A static import is never followed: an
outside answer, or a list when a Java file declares the name. A record's accessor (`p.x()`) gets
no answer.

Three answers are wrong: a bare call such as `size()` jumps to a local or field named `size`, a
`break` or `continue` label jumps to a variable of the same name, and a generic type parameter
`<T>` jumps to a class of the same name in the package. Annotation types are not recognised.

> **Jump**: goes straight to one declaration. **List**: shows the candidates, best first, and the
> reader picks. **Outside answer**: says the name comes from outside the repository. **Card**: a
> reference card for a built-in name. **†**: read from the code, not yet run. The statuses are
> defined on the [index](../parser-support.md#statuses). Where a row has several entries, the
> statuses follow their order.

On this page: [Declarations](#declarations), [Uses](#uses), [Imports](#imports), [Documentation on hover](#documentation-on-hover), [Highlighting](#highlighting).

## Declarations

What is recognised as something you can jump to.

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Class, interface or enum | `class View { … }` then `new View()` in another file of the package | Yes. A use jumps to it. | Works | `java.imp.same-package-and-wildcards` |
| Record | `record Point(int x, int y) {}` then `Point p` | Yes. `Point` jumps to it. | Works | `java.imp.same-package-and-wildcards` |
| Record accessor | `p.x()` on a `Point` | No. `x` gets nothing. | Gap, to fix | `java.def.record-accessor` |
| Enhanced-for variable | `for (String s : names) use(s);` | Yes. `s` jumps to it. | Works | `all.def.lexical-scope-jump` |
| Field and method | `class A { void same(){} void run(){ same(); } }` | Yes. A bare use inside the class jumps. Overloads give a list. | Works | `java.mem.bare-members-of-enclosing-class` |
| Enum constant | `enum Color { RED }` then `Color.RED` | Yes, reached through a list, even with one candidate. | List | `all.mem.member-access-lists` |
| Catch parameter | `catch (IllegalStateException problem) { use(problem); }` | Yes, inside its handler. | Works | `java.def.catch-parameter` |
| try-with-resources variable | `try (Stream in = open(); Stream c = wrap(in)) {}` | Yes, in later resources and the body. | Works | `java.def.try-resource` |
| Local under a `case` label | `case 0: int count = 3; break; default: count = 7;` | Yes, also in later groups of the switch. | Works | `java.def.switch-block-locals` |
| Lambda parameter | `apply(n -> n + this.n)` | Yes, inside the lambda. | Works | `java.def.lambda-parameters` |
| `instanceof` pattern variable | `if (x instanceof String t && ok(t)) use(t);` | Yes, along the path where the match holds, through `!`, `&&`, ternaries and loops. | Works | `java.def.instanceof-pattern-flow` |
| A negated match that exits | `if (!(x instanceof String t)) return;` `use(t);` | Yes, for the rest of the block. A complex exit or a loop gives a list. | Works | `java.def.instanceof-guard-exit` |
| `case` pattern | `case String t when ok(t) -> use(t);` | Yes, in its guard and its own case. | Works | `java.def.switch-case-patterns` |
| Generic type parameter | `class T` in the package, then `class Box<T> { T value; }` | Not a declaration: every `T`, the one in `<T>` too, jumps to `class T`. Otherwise nothing or a list. | Wrong, to fix | `java.def.generic-type-parameters` |
| Annotation type | `public @interface Cached {}` then `@Cached void f()` | No. A list of other `Cached`s, or nothing. † | Gap, to fix | `java.def.annotation-types-not-indexed` |

## Uses

What you get when you point at a name.

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| `this.x` | `this.n` | Jump in the innermost named class. Not found gives a list. `super.x` gives a list. | Works | `java.mem.this-receiver` |
| A bare call with a local of the same name | `int size = 2; return size();` | The call jumps to the variable `size`. | Wrong, to fix | `java.def.bare-call-jumps-to-local` |
| A `break` or `continue` label | `outer: for (;;) { break outer; }` with a field `outer` | `break outer` jumps to the field. | Wrong, to fix | `all.def.break-continue-labels` |
| A method call on a variable of a declared type | `void f(View v) { v.render(); }`, `View w = new View(); w.render();` | A list of every `render`, with `View`'s first. Never a jump. | List | `all.mem.receiver-hint-orders-list` |
| A method call on a `var` variable | `var z = new View(); z.render();` | A list of every `render`, in no particular order of class. | List | `all.mem.member-access-lists` |
| A static method or a field through a variable | `View.make()`, `v.width` | A list, even with one candidate. For `View.make()`, `View`'s methods come first. | List | `all.mem.member-access-lists` |
| An enum constant in a `case` label | `switch (c) { case RED: … }` | A list. | List | `all.def.ranked-name-lookup` |
| A bare call to an interface's default method | `hi()` inside a class that implements the interface | A list. | Works | `java.mem.bare-members-of-enclosing-class` |
| The left of `.` or `::` | `String Bill; … Bill::trim` and `Bill::new` | A local or field `Bill` wins. `Bill::new` jumps to the type. | Works | `java.def.qualifier-and-method-reference-roles` |

## Imports

How names from other files are found.

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Single-type import | `import prices.Bill; void print(Bill b)` | Jump, ahead of a `Bill` in the same package. A missing target gives an outside answer or a list. | Works | `java.imp.single-type-import-precedence` |
| Same package and wildcard imports | `package report; import prices.*; Bill b;` | Jump: the same package first, then the wildcard. Several give a list. | Works | `java.imp.same-package-and-wildcards` |
| Static import | `import static java.lang.Math.abs; abs(5)` | Never followed: an outside answer, or a list if any Java file declares `abs`. | Gap, to fix | `java.imp.static-import` |
| Nested and qualified types | `import java.util.Map.Entry;` | A list, never a jump. | Gap, to fix | `java.imp.nested-and-qualified-types` |

## Documentation on hover

What the hover card shows for a declaration.

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Javadoc | `/** Reads {@link Bill}. <p>More. */` | The text, across annotations. Only `{@code …}` is formatted; `{@link …}`, `<p>`, `{@inheritDoc}` and `@see` are shown as typed. | Gap, to fix | `java.doc.javadoc-inline-tags` |

## Highlighting

What is coloured.

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Java source | `public class F { int x = 1; }` | Coloured. | Works | `java.hl.upstream-query` |
