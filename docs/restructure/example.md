# Worked example

Two passages from `docs/code-intelligence.md` at `b7d8fa01`, rewritten under the rules in
`AGENTS.md` ("Writing the documents"). The first is the problem as the owner described it. The
second shows what the remaining design prose looks like.

## 1. C++ scope rules in the top-level design page

Lines 613–667 sit in the middle of one 107-line paragraph (lines 591–697) under "Tier 0: the
parser". As printed:

```text
In `using api::Number`, navigation looks up `api` where the declaration
appears. Inside an out-of-line definition such as `int detail::Reader::run()`,
lookup checks local scopes first, including the function's own template
parameters, then `detail::Reader`, `detail` and its parents. For example,
in `template<class Number> int d::run(int *value)`, the type parameter
hides a function named `Number` in the namespace named by `d`. With
`template<auto Number>`, the value parameter hides a namespace type.
A class template's inline methods see class members before the class
template parameters. Names declared inside a template-template parameter
stay inside its parameter list. The local parameters in a C++20
`requires(T value) { ... }` expression are visible in its requirements.
An outer `value` is visible again after the closing brace.
A function parameter, including a defaulted
parameter or pack, is visible after its declarator in later parameters,
the `noexcept` expression and the trailing return type. In a function
returning a function pointer, the returned type can also use those
names. A callback's own parameters go out of scope at the end of its
declarator.
When the parser cuts a callback `typedef` short, navigation retries the
whole declaration without `typedef`. An initializer such as
`decltype(int{value})` or a nested lambda still belongs to the callback.
A lambda inside a typedef can declare callbacks of its own. Their parameters
stay within their respective declarators, and the enclosing callback's
parameters are visible again after the lambda. If a nested suffix fails
to parse, navigation retries the enclosing declaration without that suffix.
In a member pointer such as
`(Reader::*F)` the retry also leaves out `Reader::`. This can omit a
reference to the owner. Each callback in a comma-separated declaration
has its own parameters, including in `const & noexcept(...)` and in the
trailing return type. Navigation checks that the parameter list and
statement end at the same source positions in the new parse. The names
still declare type aliases. The documentation card uses comments above
the original `typedef` keyword, including comments between a leading
attribute and the keyword. A comment between the keyword and the type stays inside the
declaration. Navigation omits an unverified suffix so a
use in `noexcept` cannot be mistaken for a new parameter.
In `template<int (*F)(int Number)>`, the body can use
`F`, while the callback's `Number` leaves an outer type of that name
visible. If `api` in `using api::Number` is itself
a template parameter, navigation keeps both interpretations instead of
following an outer namespace named `api`. The definition's owner also
determines where a local namespace directive contributes. Navigation
resolves the qualifier at the definition, component by component, so a
namespace alias or a reopened namespace keeps its identity.
When lookup needs an owner it cannot establish, navigation keeps both
interpretations. This can happen with a class alias, a template argument,
a macro in the qualifier or a missing closing brace on the function.
A directive in a sibling namespace or a block that has ended does not
contribute. Later components of a qualified name follow the
named namespace's own directives, including nested inline and unnamed
namespaces. The search visits each namespace once per step and checks
up to 256 directives per step. Conflicting owners, missing targets, a
transitive import that could change the enclosing scope or an exhausted
search can leave both interpretations possible. In that case navigation
offers candidates for the condition name.
```

### What the 35 sentences are

| Sentences | What they are | Where they go |
| --- | --- | --- |
| 1 (29: "when lookup needs an owner it cannot establish, navigation keeps both") | The general rule, already stated at lines 561–578 | Stays once, in `navigation/how-it-works.md` |
| 11 (7–10, 13, 19, 21–23, 25, 35) | What a C++ reader gets | Rows that #275 already has on its C++ and C pages (below) |
| 1 (11: a callback's parameters end with its declarator) | Checked by running it | Fixtures `cpp/callback-parameters.cpp` and `c/callback-parameters.c` (#278) |
| 22 (the rest) | How one piece of code decides whether `Number` in `while (Number(*value) = ptr)` is a type or a value | Nowhere in the prose. The tests in `crates/server/tests/navigation_sources.rs` state them. Entry `cpp.def.grouped-condition-declarator` in #275's C++ notes names the code (about 820 lines) |

Two of the sentences are worse than long:

- Read as a description of C++ name lookup, sentences 1–4 are false. Ordinary uses never
  resolve through namespaces or qualifiers (`cpp.def.namespace-members` and
  `cpp.mem.qualified-names` give a list). The sentences describe only how a condition's
  declarator is classified. #275 lists the mismatch on its disagreements page.
- Sentence 3 says a template type parameter hides an outer name. Fixture
  `cpp/template-type-parameters.cpp` shows the opposite for ordinary uses: `T` jumps to a
  struct `T` (a known failure).

### The rewrite

There is no C++ text left in the design page. The general rule at lines 573–578 stays as one
paragraph, with one clause and the reason added:

> **More than one answer means a list.** Steps 1 to 4 jump only when the code gives exactly one
> answer. Where it gives several, or where the parser cannot tell how to read a construct, the
> result is a list. A wrong jump made silently costs more trust than a choice.

A C++ reader finds the behaviour in #275's C++ page, which already has these rows:

| Declaration | Example | Recognised | Entry |
| --- | --- | --- | --- |
| Other parameters | `int run(int (*f)(int n))`, `template<int N>`, `requires(T v) {…}` | Yes, and each stays inside its own parameter list. | `cpp.def.prototype-parameter-scope` |
| Callback typedef with a suffix | `typedef auto (*F)(int value) noexcept -> decltype(value);` | Yes. `F` is a type, and `value` in the suffix jumps to the parameter. Q2 | `cpp.def.callback-typedef-recovery` |
| Parenthesised declarator in a condition | `while (Number(*value) = 7)` | A declaration when `Number` is a type in the file, a call when it is a value, and a list of both when unknown. Q2 | `cpp.def.grouped-condition-declarator` |

Its "Documentation on hover" table has the typedef comment rule
(`cpp.doc.recovered-callback-typedef`). Q2 is #275's question whether code written for
constructed cases like these stays.

**Result:** 55 lines become none in the design page, and three existing table rows. What a
reader gets is in those rows and the fixtures. Of the 22 implementation sentences, 15 have a
named test and one cites its code. The other six (5, 6, 17, 18, 30 and 32) have neither a test nor an entry: G11 adds
them to the notes of `cpp.def.grouped-condition-declarator` as untested behaviour, so the gap
stays visible without returning to the prose. Of the two wrong statements, one is removed and
the other is recorded as a disagreement.

## 2. Which comment a hover card shows

Lines 409–416, 446–473 and 492–509 (54 lines) state the rules every language shares for the
hover card's text. The per-language bullets and directive lists between them (lines 417–445,
474–491) go to #275's "Documentation on hover" tables, which already have a row for each.
Rewritten as `navigation/documentation-excerpts.md`:

```markdown
# Documentation on hover

When you point at a name that resolves, its card shows the declaration's signature and the
comment that documents it, from the same snapshot. No language server is involved, so the
comment is found by where it sits.

## Which comment

The card takes the comment directly above the declaration: the nearest group of line comments,
or one block comment. Each language's documentation forms count (JSDoc, Javadoc, Doxygen,
docstrings, Rust's `///` and `#[doc]`). Decorators and attributes are stepped over, and a
comment between them and the name is the nearer one. A blank line or other code in between
means the comment is about something else, so the card has no text.

Comments that are not about the declaration are skipped, and the description next to them
still shows:

- copyright and licence headers, including SPDX lines;
- "generated by" and "do not edit" notices;
- tool directives, such as `//go:noinline`, `# type: ignore` or `// eslint-disable-next-line`.

What each language treats as documentation, as a notice or as a directive is in the
"Documentation on hover" table of its [language support page](../parser-support.md).

## What the card shows

The comment keeps its paragraphs, line breaks and the indentation of examples. Comment markers
and the common margin are removed. Lists, emphasis, code and parameter and return descriptions
are rendered. Links, URLs and HTML are shown as typed
([D35](decisions/d35-docs-beside-code.md)). Text over 320 characters is cut with an ellipsis.
The signature is the source line where the name starts.
```

**Result:** 54 lines of rules become about 25 lines a person can read in a minute. The design page
keeps the rules a reader relies on and gives the one limit a reader can reach. The details, such
as which licence phrases end a notice or the 64-sibling search limit, are rows in #275's
every-language notes (`all.doc.notice-licence-phrases`, `all.doc.walk-limit-64`), each with
its test.
