# C#

A simple name is looked up the way the compiler does: enclosing types, then each namespace level with its declarations, aliases
and `using` directives. Types of different arity (`Panel` and `Panel<T>`) are told apart, and
partial types are joined across files. Locals, parameters, pattern variables, `out var`, LINQ
range variables, catch variables, `using` resources and lambda parameters have their real
scopes.

`this.X` jumps to a member of the enclosing type, and overloads give a list. Any other member
access is a list. When the variable is declared with the type's name (`Widget p`,
`Widget w = new Widget()`), that type's members come first. With `var`, a nullable `Widget?`, or a
static call `Widget.Make()`, they do not. In a type with a base class, a name
that another type also declares gives a list, because base classes are not followed. Namespaces
from assemblies and NuGet packages are not read.

Not recognised today: delegates, events with accessors, a record parameter read as a property
from another type (`p.X`), and attribute names written without `Attribute`.

On this page: [Declarations](#declarations), [Uses](#uses), [using directives](#using-directives), [Documentation on hover](#documentation-on-hover), [Highlighting](#highlighting).

## Declarations

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Type in a namespace | `namespace App.UI;` and `namespace App { namespace UI { } }` | Yes. Block, nested, dotted and file-scoped namespaces are the same namespace across files. | Works | `cs.def.namespace-declarations` |
| Generic types of different arity | `Panel` and `Panel<T>`, `typeof(Pair<,>)` | Different types. A use jumps to the one with the matching number of type arguments. | Works | `cs.def.type-arity` |
| Type parameter | `class Test<T> { void Run() { _ = typeof(T); } }` | Yes, and it hides an outer type of the same name. | Works | `cs.def.type-parameters` |
| `file` class | `file class Local {}` | Yes, visible in its own file only. | To be removed | `cs.def.file-local-types` [#339](https://github.com/JosephWest2/review_master/issues/339) |
| Partial type | `partial class Panel` in two files | One type. A member declared in one part jumps. A member both parts declare gives a list. | List | `cs.def.partial-types` |
| Escaped identifiers | `@Open`, `Open` and `\U0000004F` | The same name. | Works | `cs.def.escaped-identifiers` |
| Local, parameter, loop variable and local function | `void Run(T x, params int[] rest) { int local = 3; Use(local); }` | Yes, ahead of members. A local is hidden in its own initializer. | Works | `cs.def.locals-and-parameters` |
| More locals | `foreach (var item in xs)`, `var (a, b) = pair;`, `const int Max = 3;`, `nameof(xs)`, `T Id<T>(T x)` | Yes. A use jumps to the declaration. | Works | `cs.def.locals-and-parameters`<br>`cs.def.type-parameters`<br>`cs.def.pattern-and-out-variables` |
| Pattern and `out` variables | `if (int.TryParse(s, out var n)) return n;` | Yes, in the pattern's scope. | Works | `cs.def.pattern-and-out-variables` |
| Variables in conditions and unbraced statements | `lock (this) int.TryParse("4", out var n);` | A condition variable lasts to the end of the block. A local in an unbraced statement ends with it. | Works | `cs.def.condition-and-embedded-statement-scopes` |
| Locals in `switch` sections | `case 0: var count = 3; break; default: count = 7;` | Unbraced sections share the switch block. Case patterns and guards bind in their own section. | Works | `cs.def.switch-sections` |
| LINQ range variables | `from n in xs join i in ys on n equals i` | Yes, after their clause. `into` starts a new set. | To be removed | `cs.def.linq-range-variables` [#339](https://github.com/JosephWest2/review_master/issues/339) |
| Catch variable | `catch (Exception problem) when (Check(problem)) { }` | Yes, in the filter and the handler. | Works | `cs.def.catch-parameter-and-filter` |
| `using` and `fixed` resources | `{ using var s = Open(); s.Flush(); }` | Yes, for the statement, or to the end of the block for `using var`. | Works | `cs.def.using-and-fixed-resources` |
| Lambda and anonymous method parameters | `Func<string,string> echo = value => value + this.value;` | Yes, inside the lambda. | Works | `cs.def.lambda-and-anonymous-method-parameters` |
| `value` in a setter and `field` in a property | `set => this.value = value;` | No declaration: nothing. | Works | `cs.def.accessor-value-and-field` |
| Declarations under `#if` | `#if NET8_0 class Shim {} #else class Shim {} #endif` | Every branch is kept: a list when both declare. A declaration only in an inactive branch still jumps. † | List | `cs.def.conditional-compilation` |
| Delegates, events with accessors, and some parameters | `record P(int X); … p.X`, operator and indexer parameters | No. Nothing or a list. † | Gap, to fix | `cs.def.undeclared-member-kinds` [#347](https://github.com/JosephWest2/review_master/issues/347) |
| Primary-constructor parameter | `class Svc(int logger) { private readonly int logger = logger; }` | Yes, in the type after its list. An initializer or base argument jumps to the parameter, a member body to a member of the same name. | Works | `cs.def.primary-constructor-parameter` |
| Primary-constructor parameter named like its type, before a member | `record V(Device Device) : B(Device.Latitude)` | The parameter before an instance member, the type before a static member, constant, nested type or enum member. A list of both where the tree has the type but not the member. Where it has neither, as for a value named like a type outside the tree. Where used from the parameter lists the uses go-to answers with it. | Works | `cs.def.primary-constructor-type-named-qualifier` |
| Field, property, local, method parameter or typed lambda parameter named like its type, before a member | `Status Status { get; } … Status.Closed` | The same as a primary-constructor parameter where the tree has the type. Where it does not, see the next two rows. | Works | `cs.def.value-named-like-its-type` |
| A value named like a type outside the tree, before a member | `TimeSpan TimeSpan; … TimeSpan.Zero` | Where the declaration writes the type as the value's name and the tree also writes the same member after the type's name with no value of that name in scope: nothing, as for the type. Otherwise the value. | Works | `cs.def.value-named-like-an-outside-type` |
| A value named like a type outside the tree, before a static or enum member the tree reaches no other way | `TimeSpan TimeSpan; … TimeSpan.MaxValue` | Jumps to the value, where the compiler reads the type. Telling the two apart needs the framework's names, which the parser does not carry ([D3](../decisions/reading.md#d3-navigation-without-a-language-server)); not planned. | Limit | `cs.def.value-named-like-an-outside-type-unseen` |
| More primary-constructor parameter uses | A use in another part of a partial type, `[Foo(nameof(x))]`, `class C(params int[] x)` | Nothing or a list. Where used lists a use in another part when its file declares the type `partial` and go-to there does not jump to another declaration. | Gap, to fix | `cs.def.primary-constructor-more-uses` [#428](https://github.com/JosephWest2/review_master/issues/428) |
| Members a source generator creates | `[ObservableProperty] string name;` then `Name = "x";` | No. Generated files committed to the repository are read. † | Not supported | `cs.def.source-generated-members` |

## Uses

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A simple name | `namespace Domain.View { class App { Model m; } }` | Jump to the declaration the compiler would find through enclosing types, namespaces, aliases and `using`s. With a base class in play, a list. | Works | `cs.def.enclosing-type-and-namespace-lookup` |
| A method's or local function's own name, shared by a parameter | `void Visit(int Visit)`, `int count(int count)` | Never the parameter: what the name gives without one, a jump to the method or local function, or a list holding it for an overload or an explicit interface implementation. `nameof(p)` in an attribute above it still jumps to the parameter `p`. | Works | `cs.def.declaration-name-vs-variable` |
| An attribute | `[JsonProperty("id")]` with `class JsonPropertyAttribute` | Nothing, or unrelated names: the `Attribute` suffix is not added. `[JsonPropertyAttribute]` jumps. † | Gap, to fix | `cs.def.attribute-names` [#347](https://github.com/JosephWest2/review_master/issues/347) |
| A named argument or initializer member | `Foo(count: count)`, `new W { Name = Name }` | The member jumps to `W.Name`. An inherited member, or a type that is not found, gives a list of members of that name. The label `count` gets nothing or a list of fields of that name: the callee's parameter is not looked up. Never a local. | Gap, to fix | `cs.def.named-arguments-and-initializer-members` [#425](https://github.com/JosephWest2/review_master/issues/425) |
| `this.X` | `this.Paint(3)` in `partial class Panel` | Jump to the member in any part, or a list of overloads. | Works | `cs.mem.this-member` |
| A method call on a variable of a declared type | `void F(Widget p) { p.Draw(); }`, `Widget w = new Widget(); w.Draw();` | A list of every `Draw`, with `Widget`'s first when the type is written as a plain name. Never a jump. | List | `cs.mem.receiver-member-list` |
| A method call on a nullable type | `void G(Widget? q) { q?.Draw(); }` | A list of every `Draw`, in no particular order of type. | Gap, to fix | `cs.mem.nullable-receiver-type` [#327](https://github.com/JosephWest2/review_master/issues/327) |
| A method call on a `var` variable | `var reader = new JsonTextReader(sr); reader.Read();` | A list with no ordering by type. | List | `cs.mem.var-type-inference` |
| A `?.` call | `obj?.M()` | A list, even with one candidate. | List | `cs.mem.receiver-member-list` |
| A static member or enum member through its type | `Widget.Make()`, `Color.Red` | Jump to the member of the type the name finds, or a list of its overloads, `#if` twins or same-named types in one namespace. A list of every member of the name where a value of that name is in scope (`Color Color`), where the member is an instance member outside `nameof` (a property inherited from outside the snapshot can hide the type), where a file declaring the type has a parse error or a skipped file names it, or where a call could reach a base class that is outside the snapshot, unread or declares a method of the name. | Works | `cs.mem.named-type-access` |
| A name in a class with a base class | `class Child : Parent { void Run() { Render(); } }` | A list of the class's own and possibly inherited candidates, when another type also declares the name. Without a base class, a jump. | List | `cs.mem.inherited-members-base-list` |
| `base.M()` | `base.Print();` in `class Panel : Parent` | A list by name, including the class's own `Print`. | List | `cs.mem.base-chain-tracing` |
| An overloaded method | `Render(1)` with `Render(int)` and `Render(double)` | A list of every overload. `new Foo(1)` jumps to the type. | List | `cs.mem.overload-resolution` |
| A call with explicit type arguments | `Price<int>()` | Jump when one method has that many type parameters, a list otherwise. | List | `cs.mem.explicit-type-arguments` |
| `this.M(…)` with extension methods | `this.Render("a")` with `Render(int)` and `Render(this Canvas, string)` | The arguments are counted against the methods and extension methods. A list, possibly with extensions for other types. `this.Render()` with a parameterless `Render()` jumps to it. | Works | `cs.mem.extension-methods-on-this` |
| C# 14 extension blocks | `extension<T>(Canvas<T> c) { public void Render(string v) {} }` | Their methods appear in lists as extension methods. | To be removed | `cs.mem.extension-blocks` [#339](https://github.com/JosephWest2/review_master/issues/339) |
| Where used, through an alias of a generic type | `using Options = IOptions<object>;` then `Options o` | `Options` jumps to `IOptions`, but its uses are missing from the uses of `IOptions`, and nothing marks the list as incomplete. | Wrong, to fix | `cs.ref.generic-alias-uses-missed` [#436](https://github.com/JosephWest2/review_master/issues/436) |

## `using` directives

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| `using N;` | `using Library; … typeof(Widget)` | Jump to a type declared directly in `N`, in any file. Two `using`s supplying the name give a list. | Works | `cs.imp.using-namespace` |
| Framework and package namespaces | `using System; … new Exception()` | Not read: nothing, or a list of names spelled the same in the repository. | Limit | `cs.imp.external-namespaces` |
| `using` alias | `using Store = Data.Store;` | Jump to the target. An outside answer when the target is not in the repository. | Works | `cs.imp.using-alias` |
| `using static` | `using static Defaults; Price();` | Jump to a public static member, constant, enum member or nested type of `Defaults`, otherwise a list. | Works | `cs.imp.using-static` |
| `global using` | `Globals.cs: global using Data;` | Applies to every file. Implicit usings from the `.csproj` are not read. | Works | `cs.imp.global-using` |
| `using` inside a namespace | `namespace Domain.View { using …; }` | The type the compiler would choose. | Works | `cs.imp.directive-placement` |
| Qualified names | `Container<int>.Item nested;`, `global::X` | Jump to the last part. An unknown qualifier gives a list. A namespace part itself gets nothing. † | Works | `cs.imp.qualified-names` |

## Documentation on hover

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| XML doc comments | `/// <summary>Reads.</summary>` | The text with its tags, as typed. | Gap, to fix | `cs.doc.xml-doc-raw` [#331](https://github.com/JosephWest2/review_master/issues/331) |
| Generated-file headers | `// <auto-generated />` | Not shown. | To be removed | `cs.doc.notice-auto-generated` [#341](https://github.com/JosephWest2/review_master/issues/341) |

## Highlighting

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| C# source | `.cs` and `.csx` files | Coloured. | Works | `cs.hl.upstream-query` |
