# Java

Classes, interfaces, enums, records and their components, methods, fields, locals, parameters,
lambda parameters, catch parameters, try resources and pattern variables are recognised. A bare
name or `this.x` inside a class jumps to its member, and overloads give a list. A class in the same package, or one that a
single-type or wildcard import names, jumps from any file.

A method call on any other receiver is a list. When the variable has a declared type
(`View v`, `View w = new View()`), that class's methods come first. With `var`, they do not.
Inherited members also give a list. A record's accessor (`p.x()`) gets no answer.

A nested type is named through the types around it, and a type through its package:
`import a.b.Outer.Inner;`, `Outer.Inner` and `a.b.Outer.Inner` jump. A static import jumps to the
member it names. A member around the use, or one a supertype in the snapshot declares, can hide
the import, and then the reader gets a list of both; a supertype outside the snapshot is taken to
declare none. Only a name from a package that no Java, Kotlin, Groovy or Scala file declares,
such as `java.util`, gets an outside answer, and only where nothing in the snapshot can take the
name first: an inherited member, or an enum constant in a `case` label, gives a list instead. A
name in a declared package that the index does not know gets nothing.

In a project that mixes Java with Kotlin, Groovy or Scala, a name a Java class inherits from a
superclass in one of those languages can be answered as outside this project.

Annotation types are not recognised.

On this page: [Declarations](#declarations), [Uses](#uses), [Imports](#imports), [Documentation on hover](#documentation-on-hover), [Highlighting](#highlighting).

## Declarations

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Class, interface or enum | `class View { … }` then `new View()` in another file of the package | Yes. A use jumps to it. | Works | `java.imp.same-package-and-wildcards` |
| Record | `record Point(int x, int y) {}` then `Point p` | Yes. `Point` jumps to it. | Works | `java.imp.same-package-and-wildcards` |
| Record accessor | `p.x()` on a `Point` | No. `x` gets nothing. | Gap, to fix | `java.def.record-accessor` [#346](https://github.com/JosephWest2/review_master/issues/346) |
| Enhanced-for variable | `for (String s : names) use(s);` | Yes. `s` jumps to it. | Works | `all.def.lexical-scope-jump` |
| Field and method | `class A { void same(){} void run(){ same(); } }` | Yes. A bare use inside the class jumps. Overloads give a list. | Works | `java.mem.bare-members-of-enclosing-class` |
| Catch parameter | `catch (IllegalStateException problem) { use(problem); }` | Yes, inside its handler. | Works | `java.def.catch-parameter` |
| try-with-resources variable | `try (Stream in = open(); Stream c = wrap(in)) {}` | Yes, in later resources and the body. | Works | `java.def.try-resource` |
| Local under a `case` label | `case 0: int count = 3; break; default: count = 7;` | Yes, also in later groups of the switch. | Works | `java.def.switch-block-locals` |
| Lambda parameter | `apply(n -> n + this.n)` | Yes, inside the lambda. | Works | `java.def.lambda-parameters` |
| `instanceof` pattern variable | `if (x instanceof String t && ok(t)) use(t);` | Yes, along the path where the match holds, through `!`, `&&`, ternaries and loops. | Works | `java.def.instanceof-pattern-flow` |
| A negated match that exits | `if (!(x instanceof String t)) return;` `use(t);` | Yes, for the rest of the block. A complex exit or a loop gives a list. | Works | `java.def.instanceof-guard-exit` |
| `case` pattern | `case String t when ok(t) -> use(t);` | Yes, in its guard and its own case. | Works | `java.def.switch-case-patterns` |
| Generic type parameter | `class T` in the package, then `class Box<T> { T value; }` | Yes, on classes, interfaces, records, methods and constructors. `T` jumps to the parameter inside the declaration, inner classes included, and to `class T` outside it. | Works | `java.def.generic-type-parameters` |
| Annotation type | `public @interface Cached {}` then `@Cached void f()` | No. `@Cached` is a type use: a list of other types named `Cached`, or nothing. A simple name never matches a field. A qualified name (`@Outer.Cached`) is not covered and can still list a same-named field. | Gap, to fix | `java.def.annotation-types-not-indexed` [#346](https://github.com/JosephWest2/review_master/issues/346) |

## Uses

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A method's own name, shared by a parameter | `void rollbackOnly(boolean rollbackOnly)` | Never the parameter. A jump to the method, or a list holding the method with its overloads and any same-named field of the class, the field first. | Works | `java.def.declaration-name-vs-variable` |
| `this.x` | `this.n` | Jump in the innermost named class. Not found gives a list. `super.x` gives a list. | Works | `java.mem.this-receiver` |
| A bare call with a local of the same name | `int size = 2; return size();` | The call jumps to the method `size`. A call never names a local or parameter. A bare call or `this.size()` never names a field either. A call through another receiver, such as `Wrapper.builder().snapshotName(…)`, keeps a same-named field among its candidates, because Lombok and records generate such methods with no declaration. | Works | `java.def.bare-call-jumps-to-local` |
| A method call on a variable of a declared type | `void f(View v) { v.render(); }`, `View w = new View(); w.render();` | A list of every `render`, with `View`'s first. Never a jump. | List | `all.mem.receiver-hint-orders-list` |
| A method call on a `var` variable | `var z = new View(); z.render();` | A list of every `render`, in no particular order of class. | List | `all.mem.member-access-lists` |
| A static method or enum constant through its type | `View.make()`, `Color.RED` | A list, even with one candidate. For `View.make()`, `View`'s methods come first. | Gap, to fix | `java.mem.named-type-access` [#370](https://github.com/JosephWest2/review_master/issues/370) |
| A field through a variable | `v.width` | A list, even with one candidate. | List | `all.mem.member-access-lists` |
| An enum constant in a `case` label | `switch (c) { case RED: … }` | A list. | List | `all.def.ranked-name-lookup` |
| A bare call to an interface's default method | `hi()` inside a class that implements the interface | A list. | Works | `java.mem.bare-members-of-enclosing-class` |
| The left of `.` or `::` | `String Bill; … Bill::trim` and `Bill::new` | A local or field `Bill` wins. `Bill::new` jumps to the type. | Works | `java.def.qualifier-and-method-reference-roles` |

## Imports

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Single-type import | `import prices.Bill; void print(Bill b)` | Jump, ahead of a `Bill` in the same package. A missing target gives an outside answer or a list. | Works | `java.imp.single-type-import-precedence` |
| Same package and wildcard imports | `package report; import prices.*; Bill b;` | Jump: the same package first, then the wildcard. Several give a list. | Works | `java.imp.same-package-and-wildcards` |
| Static import | `import static a.b.C.abs;` or `import static a.b.C.*;` then `abs(5)` | Jump to `C.abs`. Overloads give a list. A method of a class around the call, or one a supertype in the snapshot declares, gives a list of it and the import. `java.lang.Math.abs` is outside. | Works | `java.imp.static-import` |
| Nested and qualified types | `import a.b.Outer.Inner;`, `Outer.Inner x`, `a.b.Outer.Inner x` | Jump to `Inner`. Each part names its type. `Map.Entry` after `import java.util.Map;` is outside. | Works | `java.imp.nested-and-qualified-types` |
| Member type in scope | `class Outer { static class C {} static class D extends C {} }`, with another `C` in the package | For a simple, unqualified type name, the innermost class’s own or inherited type comes before imports and the package. This applies only through indexed top-level or member classes, interfaces and enums. Private types stay in their declaring class. Package access must hold along the inheritance path. | Works | `java.imp.nested-and-qualified-types` |
| Other type contexts | `record R(C f) {}`, `b.new C()` | The ordinary lookup rules apply to records, annotation types, anonymous and local classes, enum constant bodies, qualified names and creations, and permits clauses. The answer may be a list or a package type. | Wrong, to fix | `java.imp.member-type-other-contexts` [#556](https://github.com/JosephWest2/review_master/issues/556) |
| Member type past a supertype that cannot be read | `class Outer { static class C {} static class Err extends Exception { C c; } }` | The usual import, package or list answer. The search stops if a supertype is outside the snapshot, in Kotlin, Groovy or Scala, or ambiguous, or if it would visit more than 64 supertypes. An unsearched type could declare the member. | Wrong, to fix | `java.imp.member-type-past-unreadable-supertype` [#556](https://github.com/JosephWest2/review_master/issues/556) |

## Documentation on hover

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Javadoc | `/** Reads {@link Bill}. <p>More. */` | The text, across annotations. Only `{@code …}` is formatted; `{@link …}`, `<p>`, `{@inheritDoc}` and `@see` are shown as typed. | Gap, to fix | `java.doc.javadoc-inline-tags` [#331](https://github.com/JosephWest2/review_master/issues/331) |

## Highlighting

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Java source | `public class F { int x = 1; }` | Coloured. | Works | `java.hl.upstream-query` |
