# C++

Everything on the [C page](c.md) holds for C++ as well. This page adds what C++ brings.

Classes, structs, type aliases, lambdas, condition and range-for variables, catch parameters and
captures are recognised, and a use in the same file jumps. A class used in another file jumps
when its header is included. Inside a method defined in the class body, a member of that class
(`x`, `this->x`, `draw()`, `this->draw()`) jumps. Any other method call is a list. When the
variable is declared with the class's name (`Widget w;`, `Widget *p`, `Widget &r`,
`const Widget *p`), that class's methods come first. With `auto`, they do not. A member of a
named namespace that is the only declaration of its name jumps from inside the namespace, through
`ns::f` and after `using namespace ns;`. Base-class members, overloads and members named through
their class (`Widget::make`, `Color::Red`) give a list. An out-of-line member body (`void A::run() {}`) is never offered:
a use reaches the declaration in the class.

Wrong today: inside an out-of-line member body or a namespace, a name jumps to a global of the same
name in the cases listed under a member used inside a method, and in a template that does not parse
cleanly a constrained parameter used as a type jumps to a type of that name. A namespace's template,
named through its namespace or at its own declaration, can still jump to a type of its name outside
it, as listed below. A namespace alias (`namespace g2 = geo;`) gets no answer. The standard library
is not read, and templates and overloads are not resolved.

On this page: [Declarations](#declarations), [Uses](#uses), [Documentation on hover](#documentation-on-hover), [Highlighting and files](#highlighting-and-files).

## Declarations

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Class or struct | `class Widget { public: void draw() {} };` | Yes. `Widget w;` and `Widget()` jump to it. | Works | `c.def.top-level-kinds` |
| Base class | `class Derived : public Base {}` | Yes. `Base` jumps to it. | Works | `c.def.top-level-kinds` |
| Type alias | `using Alias = Widget;` | Yes. `Alias x;` jumps to it. | Works | `all.def.lexical-scope-jump` |
| Module and import declarations | `export module B;`, `import A;`, `export import A;` | In `.cppm` files, these statements give no links and cannot be targets. A name they mention, such as `A` in a later `A()` in that file, gets a list of other candidates or nothing. Other files, including `.tcc` and `.inl`, keep ordinary C++ lookup for `module` and `import`. The reader does not resolve modules. | Works | `cpp.hl.unmapped-extensions` |
| A member used inside a method | `struct A { int x; int get() { return x; } };`, `void A::run() { x = 3; }` | In a method defined in the class, `x`, `this->x`, `draw()` and `this->draw()` jump to the member. In an out-of-line body, a bare `x` or `draw()` gives a list of the member. With a global of the same name it jumps to the member, or gives a list of overloaded members, when the class is declared before the body in the same file. A reference return type (`int& A::get()`) works too. The global still wins when the class is declared in another file; when the parser cannot read the file cleanly, usually because of macros (54% of the C++ files in 20 open-source projects, and every file in Qt- and abseil-style code); when the file names another class, struct or namespace the same, as `struct A;` or `struct A*` anywhere, or `struct n;` in another namespace for `namespace n`; when the class has a specialisation (`template<> struct A<int>`); through a namespace alias, a `using lib::helper;` declaration or a using-directive; and for members of a base class, fields of an anonymous union, enumerators of an unscoped enum, a name in an inline or anonymous namespace used from the namespace around it, a function-pointer return type (`int (*A::fp())(int)`) and a constructor's initialiser list. | List<br>List<br>Works | `cpp.mem.implicit-members`<br>`cpp.mem.this-members`<br>`cpp.def.global-hides-enclosing-scope` |
| Out-of-line member definition | `void Widget::draw() {}`, with `void draw();` in the class | No. A use such as `w.draw()` reaches the declaration in the class through a list, and the out-of-line body is never offered. | Limit | `cpp.def.out-of-line-definition` |
| Namespace member | `namespace n { int helper(); int f() { return helper(); } }` | Yes. When the snapshot declares the name once, a use jumps to it from inside `n` or an out-of-line body such as `int n::f()`, through `n::helper`, and after `using namespace n;` in the same file. A forward or friend declaration (`struct S;`, `friend class S;`) jumps only to a declaration in its own namespace, because that is where it declares or looks for the name. These stay lists, because the program can mean another declaration: a name declared twice, as in two namespaces or in a header and again in its source file, since the code does not tell overloads from redeclarations; an unqualified call with arguments, which argument-dependent lookup can resolve in an argument's namespace; a use under a `using` declaration of the name (`using lib::helper;`), which can bring a declaration the index does not see; a longer qualifier (`lib::n::helper`), because only the innermost namespace of a declaration is recorded, while `b` in `a::b::c` is qualified by `a`; a declaration in another file that the use's file does not include, directly or through other headers, by a path found from the including file's directory or one above it or that names one file in the snapshot, because another header or the C library may supply the name; a name other than a type that also appears in an item of its namespace the parser misread, outside any function body that closes, because that item can hold a second declaration, as a macro line hides an overload or an export macro hides a class and leaves its constructor; a use in an out-of-line body of a class not read as a class, parameters included, as `class EXPORT Name {` is read as a function, because the class's unknown members come first; a member a project adds to `std`, because the standard library is not read; and every use in a file the parser cannot read cleanly, or while the index is incomplete, where a namespace or a second declaration may be missing. Where used from a use that jumps lists what the declaration lists. A use outside an `#if` whose branches each declare the name, where the parser reads only one of them, jumps to the one it reads, which some configuration compiles; a use inside one branch of an `#if`, `#ifdef` or `#ifndef` keeps the list for a declaration in another branch of it, which is never compiled with the use. With a global `int helper();` as well, `helper()` inside the namespace jumps to the namespace's own when it is declared before the use and the namespace is opened once, with the limits of a member used inside a method. A call with arguments keeps the global, because argument-dependent lookup can choose either and argument types are not read. This is keyed on the start of the whole callee, so `log.w(v)` keeps a global `log` too, while `log.z()` jumps to `n::log`. | Works<br>Works | `cpp.def.namespace-members`<br>`cpp.def.global-hides-enclosing-scope` |
| Namespace alias | `namespace g2 = geo; g2::area()` | No. `g2` gets nothing. | Gap, to fix | `cpp.imp.namespace-alias` [#350](https://github.com/JosephWest2/review_master/issues/350) |
| Template type parameter | `struct T {};` then `template<class T> T max(T a, T b)` | Yes, for `class`, `typename`, packs and template template parameters, and in a member defined outside the class. `T` jumps to the parameter inside the template and to the struct outside it. | Works | `cpp.def.template-type-parameters` |
| Constrained template parameter | `struct T {};` then `template <C T> void f(T t)` | Yes, also for `std::integral T`, `ns::C<int> T`, `C... Ts` and a default. `T` jumps to the parameter inside the template and to the struct outside it. | Works | `cpp.def.constrained-template-parameters` |
| Namespace template named like a type outside the namespace | `struct T {};` then `namespace qn { template <class> struct T {}; }`, opened once or more, and `qn::T<int> x;`, in a file that parses cleanly | `qn::T` gives the list other qualified names give. A declaration's own name in a namespace or class, such as the template's, a namespace function's or a variable's, jumps to itself where lookup would reach a namesake outside; otherwise it keeps its list. | List | `cpp.def.qualified-template-name-namesake` |
| Namespace template named like a type outside it, in other forms | A file that does not parse cleanly, including one that opens `qn` through a macro (`#define OPEN(n) namespace n {`). The template declared behind an export macro (`template <class> struct EXPORT T {};`), in another file, in an anonymous namespace inside `qn`, or only forward-declared there (`template <class> struct T;`) | `qn::T` jumps to the struct `T`. So does the template's own name in a file that does not parse cleanly, and a forward declaration's own name. | Wrong, to fix | `cpp.def.qualified-template-name-outside` [#482](https://github.com/JosephWest2/review_master/issues/482) |
| Template type parameter in a template that does not parse cleanly | A macro the parser cannot expand, such as `CONSTEXPR_M civil_time(const civil_time<U>&)`, inside the template | The parameter is not declared, so its uses get nothing. A constrained parameter used as a type answers as if it were not there: nothing, or a type of that name outside the template. | Gap, to fix | `cpp.def.template-type-parameters-misparsed` [#449](https://github.com/JosephWest2/review_master/issues/449) |
| Other parameters | `int run(int (*f)(int n))`, `template<int N>`, `requires(T v) {…}` | Yes, and each stays inside its own parameter list. | Works | `cpp.def.prototype-parameter-scope` |
| Overloads and specializations | `void f(int); void f(double); f(1);` | All are declarations. A use gives a list of every one. | List | `cpp.def.overloads-and-specializations-listed` |
| Constant of an unscoped enum | `enum Mode { FAST };` then `m == FAST` | Yes, but a use gives a list, unlike in C. | Gap, to fix | `cpp.def.unscoped-enum-constants` [#509](https://github.com/JosephWest2/review_master/issues/509) |
| Catch parameter | `catch (const int& code) { use(code); }` | Yes, inside the handler. | Works | `cpp.def.catch-parameter` |
| Range-for variable and structured binding | `for (auto& [key, value] : pairs(code)) use(key);` | Yes, in the loop body. The range expression sees the outer names. | Works | `cpp.def.range-for-binding` |
| Variable declared in a condition | `if (auto *n = next()) use(n);` | Yes, for the whole statement. In `if (int value = value + 1)` the initializer's `value` is the new variable, as C++ defines. | Works | `cpp.def.condition-declaration` |
| Variable declared in a `for` condition | `for (; Node *node = next; next = node->next)` | Yes, in the condition, update and body. | Works | `cpp.def.for-condition-declaration` |
| Parenthesised declarator in a condition | `while (Number(*value) = 7)` | A declaration when `Number` is a type in the file, a call when it is a value, and a list of both when unknown. | To be removed | `cpp.def.grouped-condition-declarator` [#338](https://github.com/JosephWest2/review_master/issues/338) |
| Lambda init-capture | `[value = value + 10] { use(value); }` | Yes, in the lambda body. The initializer reads the outer name. | Works | `cpp.def.lambda-init-capture` |
| Direct-initialized capture | `auto f{[&value(other)] { return value; }};` | Yes, as for an init-capture. | To be removed | `cpp.def.lambda-direct-init-capture` [#338](https://github.com/JosephWest2/review_master/issues/338) |
| Capture list with a syntax error | `auto f = [value()] { return value; };` | A list of the possible capture and the enclosing declaration. | Works | `cpp.def.damaged-capture-list` |
| Callback typedef with a suffix | `typedef auto (*F)(int value) noexcept -> decltype(value);` | Yes. `F` is a type, and `value` in the suffix jumps to the parameter. | Works | `cpp.def.callback-typedef-recovery` |
| A comment between `#` and a directive | `# /* old */ undef Number` in a file with syntax errors | The file is read as if the comment were not there. † | To be removed | `cpp.def.comment-between-hash-and-directive` [#338](https://github.com/JosephWest2/review_master/issues/338) |

## Uses

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A class name | `Widget w;` | Jump in the same file, or in an included header. | Works | `c.def.top-level-kinds`<br>`c.imp.quoted-include` |
| A method call on a variable of a declared type | `Widget w; w.draw();`, `void f(Widget *p)`, `Widget &r`, `const Widget *p` | A list of every `draw`, with `Widget`'s first when the variable is declared with the class's name. Never a jump. | List | `c.mem.member-access-ranked` |
| A method call on an `auto` variable | `auto a = Widget(); a.draw();` | A list of every `draw`, in no particular order of class. | List | `c.mem.member-access-ranked` |
| A member through its class or enum | `Widget::make()`, `Color::Red` | A list, even with one candidate. Across files, an uppercase qualifier puts its own members first. | Gap, to fix | `cpp.mem.named-type-access` [#370](https://github.com/JosephWest2/review_master/issues/370) |
| A name after `using namespace` | `using namespace geo; area();` | A jump when it is the only declaration of the name, with the limits of a namespace member. | Works | `cpp.def.namespace-members` |
| A name inside an out-of-line body of a namespace's class | `int detail::Reader::run() { return helper(); }` with `detail::helper` and a global `helper` | A jump to `detail::helper`, with the same limits as a member used inside a method. Without the global, a list of one. | Works | `cpp.def.global-hides-enclosing-scope` |
| A call to a lambda held in a variable | `auto sq = [](int v) { return v * v; }; sq(2);` | Jump to the variable. | Works | `all.def.lexical-scope-jump` |
| A member in a constructor's initializer list | `Derived() : x(1) {}` | A list of one. | List | `all.def.ranked-name-lookup` |
| A standard library name | `std::vector<int> v; v.push_back(1);` | Nothing. | Not supported | `c.imp.angle-include-and-system-names` |

## Documentation on hover

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A comment above a template | `/// Outer.` `template<class T>` `requires C<T>` `int read(T);` | The nearest comment, stepping over the template parameters and `requires` clause. | Limit | `cpp.doc.template-and-requires` |
| A callback typedef with a suffix | `/// Reads.` `typedef auto (*read)(int n) -> decltype(n);` | The comment above `typedef`. | Works | `cpp.doc.recovered-callback-typedef` |

## Highlighting and files

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| `.C` and `.H` files | `legacy/Matrix.C` | Coloured and navigated as C++. A Markdown fence named `C` is C. | Works | `cpp.hl.uppercase-c-and-h` |
| `.tcc`, `.inl` and `.cppm` files | `bits/vector.tcc` | Coloured and navigated as C++. Each is read as a file on its own, not inside the class or namespace around its `#include`. | Works | `cpp.hl.unmapped-extensions` |
| `.inc` files | `llvm/IR/Attributes.inc` | Plain text with no navigation. | Gap, to fix | `cpp.hl.inc-files` [#373](https://github.com/JosephWest2/review_master/issues/373) |
| Standard headers with no extension | a vendored `include/c++/vector` | Plain text with no navigation, and includes of it are not followed. | Gap, to fix | `cpp.hl.extensionless-standard-headers` [#373](https://github.com/JosephWest2/review_master/issues/373) |
