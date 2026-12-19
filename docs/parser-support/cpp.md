# C++

Everything on the [C page](c.md) holds for C++ as well, except that a callback parameter is
scoped correctly. This page adds what C++ brings.

Classes, structs, type aliases, lambdas, condition and range-for variables, catch parameters and
captures are recognised, and a use in the same file jumps. A class used in another file jumps
when its header is included. Inside a method defined in the class body, a member of that class
(`x`, `this->x`, `draw()`, `this->draw()`) jumps. Any other method call is a list. When the
variable is declared with the class's name (`Widget w;`, `Widget *p`, `Widget &r`,
`const Widget *p`), that class's methods come first. With `auto`, they do not. Members of a
named namespace, base-class members, overloads and qualified names (`ns::f`, `Widget::make`,
`Color::Red`) also give a list. An out-of-line member body (`void A::run() {}`) is never offered:
a use reaches the declaration in the class.

One answer is wrong: with a type of the same name in the file, a template parameter `T` jumps to
that type. A namespace alias (`namespace g2 = geo;`) gets no answer. The standard library is not
read, and templates and overloads are not resolved.

> **Jump**: goes straight to one declaration. **List**: shows the candidates, best first, and the
> reader picks. **Outside answer**: says the name comes from outside the repository. **Card**: a
> reference card for a built-in name. **†**: read from the code, not yet run. The statuses are
> defined on the [index](../parser-support.md#statuses). Where a row has several entries, the
> statuses follow their order.

On this page: [Declarations](#declarations), [Uses](#uses), [Documentation on hover](#documentation-on-hover), [Highlighting and files](#highlighting-and-files).

## Declarations

What is recognised as something you can jump to.

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Class or struct | `class Widget { public: void draw() {} };` | Yes. `Widget w;` and `Widget()` jump to it. | Works | `c.def.top-level-kinds` |
| Base class | `class Derived : public Base {}` | Yes. `Base` jumps to it. | Works | `c.def.top-level-kinds` |
| Type alias | `using Alias = Widget;` | Yes. `Alias x;` jumps to it. | Works | `all.def.lexical-scope-jump` |
| Method defined inside the class | `struct A { int get() { return x; } };` | Yes. Inside the class body, `x`, `this->x`, `draw()` and `this->draw()` jump to the member. | Limit | `cpp.mem.implicit-members`<br>`cpp.mem.this-members` |
| Out-of-line member definition | `void A::run() {}` | No. The declaration in the class is reached through a list, and the out-of-line body is never offered. † | Limit | `cpp.def.out-of-line-definition` |
| Namespace member | `namespace n { int helper(); int f() { return helper(); } }` | Yes, but every use gives a list of one, in the same namespace too. | Gap, to fix | `cpp.def.namespace-members` |
| Namespace alias | `namespace g2 = geo; g2::area()` | No. `g2` gets nothing. | Gap, to fix | `cpp.imp.namespace-alias` |
| Template type parameter | `struct T {};` then `template<class T> T max(T a, T b)` | No. The `T` in `class T` and both `T`s in the signature jump to the struct `T`. Without such a type, nothing, or a list of unrelated `T` types. | Wrong, to fix | `cpp.def.template-type-parameters` |
| Other parameters | `int run(int (*f)(int n))`, `template<int N>`, `requires(T v) {…}` | Yes, and each stays inside its own parameter list. | Works | `cpp.def.prototype-parameter-scope` |
| Overloads and specializations | `void f(int); void f(double); f(1);` | All are declarations. A use gives a list of every one. | List | `cpp.def.overloads-and-specializations-listed` |
| Catch parameter | `catch (const int& code) { use(code); }` | Yes, inside the handler. | Works | `cpp.def.catch-parameter` |
| Range-for variable and structured binding | `for (auto& [key, value] : pairs(code)) use(key);` | Yes, in the loop body. The range expression sees the outer names. | Works | `cpp.def.range-for-binding` |
| Variable declared in a condition | `if (auto *n = next()) use(n);` | Yes, for the whole statement. In `if (int value = value + 1)` the initializer's `value` is the new variable, as C++ defines. | Works | `cpp.def.condition-declaration` |
| Variable declared in a `for` condition | `for (; Node *node = next; next = node->next)` | Yes, in the condition, update and body. | Works | `cpp.def.for-condition-declaration` |
| Parenthesised declarator in a condition | `while (Number(*value) = 7)` | A declaration when `Number` is a type in the file, a call when it is a value, and a list of both when unknown. | To be removed | `cpp.def.grouped-condition-declarator` |
| Lambda init-capture | `[value = value + 10] { use(value); }` | Yes, in the lambda body. The initializer reads the outer name. | Works | `cpp.def.lambda-init-capture` |
| Direct-initialized capture | `auto f{[&value(other)] { return value; }};` | Yes, as for an init-capture. | To be removed | `cpp.def.lambda-direct-init-capture` |
| Capture list with a syntax error | `auto f = [value()] { return value; };` | A list of the possible capture and the enclosing declaration. | Works | `cpp.def.damaged-capture-list` |
| Callback typedef with a suffix | `typedef auto (*F)(int value) noexcept -> decltype(value);` | Yes. `F` is a type, and `value` in the suffix jumps to the parameter. | Works | `cpp.def.callback-typedef-recovery` |
| A comment between `#` and a directive | `# /* old */ undef Number` in a file with syntax errors | The file is read as if the comment were not there. † | To be removed | `cpp.def.comment-between-hash-and-directive` |

## Uses

What you get when you point at a name.

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A class name | `Widget w;` | Jump in the same file, or in an included header. | Works | `c.def.top-level-kinds`<br>`c.imp.quoted-include` |
| A method call on a variable of a declared type | `Widget w; w.draw();`, `void f(Widget *p)`, `Widget &r`, `const Widget *p` | A list of every `draw`, with `Widget`'s first when the variable is declared with the class's name. Never a jump. | List | `c.mem.member-access-ranked` |
| A method call on an `auto` variable | `auto a = Widget(); a.draw();` | A list of every `draw`, in no particular order of class. | List | `c.mem.member-access-ranked` |
| A method declared in a header and defined out of line | `w.draw()` with `void draw();` in `w.hpp` and `void Widget::draw() {}` in `w.cpp` | A list with the declaration in the header only. | Limit | `cpp.def.out-of-line-definition` |
| A member used inside a method | `x` or `this->x` | Jump inside an inline method body. A list in an out-of-line body and for members of a base class. | Limit | `cpp.mem.implicit-members`<br>`cpp.mem.this-members` |
| A qualified name | `n::helper()`, `Widget::make()`, `Color::Red` | A list, even with one candidate. Across files, an uppercase qualifier puts its own members first. | List | `cpp.mem.qualified-names` |
| A name after `using namespace` | `using namespace geo; area();` | A list of one. | Gap, to fix | `cpp.def.namespace-members` |
| A call to a lambda held in a variable | `auto sq = [](int v) { return v * v; }; sq(2);` | Jump to the variable. | Works | `all.def.lexical-scope-jump` |
| A member in a constructor's initializer list | `Derived() : x(1) {}` | A list of one. | List | `all.def.ranked-name-lookup` |
| A standard library name | `std::vector<int> v; v.push_back(1);` | Nothing. | Not supported | `c.imp.angle-include-and-system-names` |

## Documentation on hover

What the hover card shows for a declaration.

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A comment above a template | `/// Outer.` `template<class T>` `requires C<T>` `int read(T);` | The nearest comment, stepping over the template parameters and `requires` clause. | Limit | `cpp.doc.template-and-requires` |
| A callback typedef with a suffix | `/// Reads.` `typedef auto (*read)(int n) -> decltype(n);` | The comment above `typedef`. | Works | `cpp.doc.recovered-callback-typedef` |

## Highlighting and files

What is coloured and which files count as C++.

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| `.C` and `.H` files | `legacy/Matrix.C` | Coloured and navigated as C++. A Markdown fence named `C` is C. | Works | `cpp.hl.uppercase-c-and-h` |
| Standard headers with no extension | a vendored `include/c++/vector` | Plain text with no navigation, and includes of it are not followed. † | Limit | `cpp.hl.extensionless-standard-headers` |
| C++ in a `.h` file | `namespace a { … }` in `x.h` | Coloured as C (see the [C page](c.md#highlighting)). † | Gap, to fix | `c.hl.header-uses-c-query` |
