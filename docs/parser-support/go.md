# Go

Functions, types, constants, variables and parameters are recognised. A package-level name jumps
from any file of the same package in the same directory. A package-level `var` is not visible to
code above it in the same file, which gives a list. Locals and parameters jump. A variable
redeclared by a second `:=` gives a list of both lines.

A method call or field access is always a list. When the variable has a declared type
(`var s Server`, `s *Server`), that type's methods come first. When it is set with `:=`, they do
not. Imports under the module named in the root `go.mod` jump, and so does an import naming a
directory of the repository when there is no root `go.mod`. Other imports get an outside answer,
also for other modules in the same repository. A package whose name is not its last path
segment, and a dot import, give a list or nothing.

Two answers are wrong: the variable of a type switch (`switch v := v.(type)`) jumps to the outer
`v`, and a type parameter jumps to a package type of the same name. Type aliases are not
recognised, and `break` and `goto` labels get no answer. Predeclared names such as `len` and
`error` have reference cards.

> **Jump**: goes straight to one declaration. **List**: shows the candidates, best first, and the
> reader picks. **Outside answer**: says the name comes from outside the repository. **Card**: a
> reference card for a built-in name. **†**: read from the code, not yet run. The statuses are
> defined on the [index](../parser-support.md#statuses). Where a row has several entries, the
> statuses follow their order.

On this page: [Declarations](#declarations), [Uses](#uses), [Imports](#imports), [Reference cards](#reference-cards), [Documentation on hover](#documentation-on-hover), [Highlighting](#highlighting).

## Declarations

What is recognised as something you can jump to.

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Package-level function, type, constant or variable | `func Work() {}` in `b.go`, `Work()` in `a.go` | Yes. A use in any file of the package jumps to it. Build-tagged duplicates give a list. | Works | `go.imp.same-package` |
| A package `var` used above its declaration | `func f() int { return limit }` `var limit = 3` | Not from the same file: a list or nothing. Other files of the package jump. † | Gap, to fix | `go.def.package-var-before-declaration` |
| Local variable and parameter | `x := 1; use(x)` | Yes. Two declarations in the same scope, such as `err :=` twice, give a list. | Works | `all.def.lexical-scope-jump` |
| `range` variable and named result | `for i, v := range xs { total += i + v }`, `func f() (total int)` | Yes. A use jumps to it. | Works | `all.def.lexical-scope-jump` |
| A `:=` that redeclares | `a, err := g()` `b, err := g()` `return err` | After the second `:=`, a list of both lines. Between them, a jump. | List | `go.def.short-var-redeclaration` |
| Type switch and `select` variables | `func f(v any) { switch v := v.(type) { case int: return v } }` | Not declarations: `v` in the case jumps to the parameter `v`. Without an outer `v`, a list or nothing. | Wrong, to fix | `go.def.type-switch-and-select-bindings` |
| Type parameter | `type T int` in the package, then `func Max[T any](a, b T) T` | Not a declaration: every `T`, the one in `[T any]` too, jumps to `type T int`. Otherwise a list or nothing. | Wrong, to fix | `go.def.type-parameters` |
| Type alias | `type Handler = func(ctx Context) error` | No. A list or nothing for `Handler`. † | Gap, to fix | `go.def.type-alias-not-indexed` |
| Method | `func (s *Server) Run() {}` | Yes, owned by `Server`. | List | `go.mem.receiver-methods` |

## Uses

What you get when you point at a name.

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A method call on a variable of a declared type | `var s Server; s.Run()`, `func f(s *Server)` | A list of every `Run`, with `Server`'s first. Never a jump. | List | `go.mem.receiver-methods` |
| A method call on a variable set with `:=` | `t := NewServer(); t.Run()` | A list of every `Run`, in no particular order of type. | List | `all.mem.member-access-lists` |
| A field | `s.addr` | A list, even with one candidate. | List | `all.mem.member-access-lists` |
| A key in a struct literal | `Server{addr: "x"}` | A list. | List | `all.mem.member-access-lists` |
| A method promoted from an embedded struct | `type Server struct{ Base }`, `s.Hello()` | A list. | List | `all.mem.member-access-lists` |
| A method call on an interface value | `func f(r Runner) { r.Go() }` | A list. | List | `all.mem.member-access-lists` |
| A `break`, `continue` or `goto` label | `break outer`, `goto done` | Nothing. | Wrong, to fix<br>Works | `all.def.break-continue-labels`<br>`all.def.goto-labels` |

## Imports

How names from other packages are found.

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| An import under the root module | `import "example.org/project/lib"; lib.Find()` | Jump to `Find` in `lib/`. Several give a list. | Works | `go.imp.module-path-from-root-go-mod` |
| An import with no root `go.mod` | `import d "dep"` | Jump when the path names a directory of `.go` files, otherwise an outside answer. | Works | `go.imp.no-go-mod-directory-match` |
| Any other import | `fmt.Println`, another module in the same repository, `vendor/` | An outside answer, also for modules that are in the repository. † | Gap, to fix | `go.imp.outside-module` |
| A package whose name is not its last path segment | `import "gopkg.in/yaml.v3"; yaml.Unmarshal(b, &v)` | A list or nothing, instead of an outside answer or a jump. † | Gap, to fix | `go.imp.package-name-from-path` |
| Dot and blank imports | `import . "gomega"` `Expect(x)` | Not followed: a jump to a same-package name if there is one, otherwise a list or nothing. † | Not supported | `go.imp.dot-and-blank-imports` |

## Reference cards

Cards for predeclared names.

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Predeclared identifiers | `var _ = len(xs)`, `error`, `nil`, `iota` | A card for 42 names. Any `func min` or `len` method anywhere in the repository gives a list instead. | Gap, to fix | `go.card.predeclared` |
| Names that hide a predeclared one in a scope | `switch len := x.(type)`, `type Pair[len, cap any] struct{}` | No card inside that scope. | Works | `go.card.case-and-type-parameter-shadows` |

## Documentation on hover

What the hover card shows for a declaration.

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Compiler and lint directives | `// Reads.` `//go:noinline` `func read() {}` | Skipped: the card shows "Reads.". | Works | `go.doc.directives` |
| Members of a `const`, `var` or `type` group | `// Group.` `const (` `read = 1` `)` | Each member shows only its own comment, so `read` gets no text here. | Works | `go.doc.group-members` |
| A comment after a declaration on the same line | `Timeout int // seconds` | Not read as documentation (see [every language](every-language.md#documentation-on-hover)). | Gap, to fix | `all.doc.trailing-same-line-comment` |

## Highlighting

What is coloured.

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Go source | `func f() int { return 42 }` | Coloured. | Works | `go.hl.upstream-query` |
