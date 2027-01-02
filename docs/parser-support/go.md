# Go

Functions, types, type aliases, constants, variables and parameters are recognised. A
package-level name jumps from any file of the same package in the same directory, also above its
declaration. Locals and parameters jump, also from a second `:=` in the same scope, which only
assigns.

A method call or field access is a list. When the variable has a declared type (`var s Server`,
`s *Server`), that type's methods come first. When it is set with `:=`, they do not. An import is
resolved from the file's own module, its nearest `go.mod`, as the go command does: the module's own
packages, modules its `go.mod` replaces with a directory of the repository, and modules used by a
`go.work` that also uses the file's module jump, and so does a copy under `vendor/` that Go builds. A file with no readable `go.mod` above it falls
back to the root module's path, or to an import naming a directory. Any other module that a
`go.mod` of the repository declares gives a list. Other imports get an outside answer. An import with no name is
used under the name in its directory's `package` clause, or for a major version suffix and gopkg.in
under the name the go command assumes. A dot import gives a list or nothing.

Wrong today: a key of a map or slice type declared inside a function can jump to its element
struct's field. Predeclared names such as `len` and `error` have reference cards.

On this page: [Declarations](#declarations), [Uses](#uses), [Imports](#imports), [Reference cards](#reference-cards), [Documentation on hover](#documentation-on-hover), [Highlighting](#highlighting).

## Declarations

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Package-level function, type, constant or variable | `func Work() {}` in `b.go`, `Work()` in `a.go` | Yes. A use in any file of the package jumps to it. Build-tagged duplicates give a list. | Works | `go.imp.same-package` |
| A package `var` used above its declaration | `func f() int { return limit }` `var limit = 3` | Yes, a jump, also in the same file and inside a `var ( … )` group. | Works | `go.def.package-var-before-declaration` |
| A `:=` that error recovery leaves at file level | A stray brace in a function above it, in code that does not compile | No package variable. A use below it gets a list, and a parameter of the same name above it can get nothing. | Gap, to fix | `go.def.recovered-short-var` [#452](https://github.com/JosephWest2/review_master/issues/452) |
| Local variable and parameter | `x := 1; use(x)` | Yes. A local variable, constant or type hides an outer name only once it is declared: in `const time = time.Second` the second `time` is the package. | Works | `all.def.lexical-scope-jump` |
| A parameter of an interface method or a function type | `Find(message string) error`, `type Walk func(fs fs.Fs)` | Names only itself, also when a type, an import or a variable has its name, and also inside a function body (`var cb func(limit int); _ = limit` jumps to the outer `limit`). Where a parse error leaves a function literal read as a function type, as after a half-typed `var (` group above it, its parameter keeps its body's uses. | Works | `go.def.signature-parameter-vs-type` |
| A field of an anonymous struct, or a method of an anonymous interface | `func f(ev []struct{ fs fs.FS }) (fs fs.FS)` | Named only by its declaration, a selector and a literal key. A bare name it shares, such as the `fs` of `fs.FS` beside it, answers as if the field were not there. The method's own name gives the list every method declaration gives. | Works | `go.def.anonymous-struct-field` |
| A key that is a value, beside an anonymous struct with a field of its name in the same function | `func f(key int) { _ = pm{key: {}}; _ = struct{ key int }{key: 2} }` | Jumps to the anonymous struct's field, also one declared later in the function, instead of answering as any other name. | Wrong, to fix | `go.def.anonymous-struct-field-value-key` [#480](https://github.com/JosephWest2/review_master/issues/480) |
| An anonymous interface's method beside a function of its name | `pkg.F()` where the package also has `interface{ F() }` | A list of the function and the method, instead of a jump to the function. | Gap, to fix | `go.def.anonymous-member-list` [#452](https://github.com/JosephWest2/review_master/issues/452) |
| A bare name that matches an anonymous struct's field, in a file the grammar misreads | A use of `tls` beside `struct{ tls bool }` in a file with a parse error, which Go that compiles no longer gives | The field is still an answer, so the name can jump to it. | Wrong, to fix | `go.def.anonymous-struct-field-misparsed` [#452](https://github.com/JosephWest2/review_master/issues/452) |
| The name in a package clause | `package log` beside `import "log"` | Nothing. | Works | `go.def.package-clause` |
| A parameter list with ten or more names of one type | `func f(a, b, c, d, e, f, g, h, i, j int)`, also for methods, results and function literals | Yes. Every name is a parameter, although the parser reads the first ones as types. A list whose last item is a comment keeps the parser's reading. | Works | `go.def.long-parameter-lists` |
| A function type's parameter list with ten or more names of one type | `var cb func(a, b, c, d, e, f, g, h, i, j int)` | The names before the last nine answer nothing at their declaration, where other names in a function type name themselves. A use outside the function type is not affected. | Gap, to fix | `go.def.long-parameter-lists-function-type` [#473](https://github.com/JosephWest2/review_master/issues/473) |
| `range` variable and named result | `for i, v := range xs { total += i + v }`, `func f() (total int)` | Yes. A use jumps to it. | Works | `all.def.lexical-scope-jump` |
| A `:=` that redeclares | `a, err := g()` `b, err := g()` `return err` | The second `:=` and the uses after it jump to the first declaration, or to the parameter or named result, and Where used lists all of them. So do the names of a `for i = range xs`. A `:=` in an inner block, in the head of an `if`, `for` or `switch`, or in a `case` declares a new variable. | Works | `go.def.short-var-redeclaration` |
| Type switch and `select` variables | `func f(v any) { switch v := v.(type) { case int: return v } }` | Yes. In each case, `v` jumps to the `switch` line or the `case` line; outside it, to the outer `v`. | Works | `go.def.type-switch-and-select-bindings` |
| Blank identifier | `id, _, err := f()` `id, _, _ = f()` `_ "unsafe"` | Not a declaration. Every `_` gives nothing, also for Where used. | Works | `go.def.blank-identifier` |
| Type parameter | `type T int` in the package, then `func Max[T any](a, b T) T` | Yes, on functions and types, a method's receiver (`func (b *Box[U]) Get() U`) declares its own, and so does a Go 1.27 generic method (`func (b Box[T]) Map[U any](f func(T) U) Box[U]`). `T` jumps to the parameter inside the declaration and to `type T int` outside it. | Works | `go.def.type-parameters` |
| Type alias | `type Handler = func(ctx Context) error` | Yes, as any other type. Where build tags give a package an alias and a type of the same name, as in `golang.org/x/tools/go/analysis`, a use gets a list of both. | Works | `go.def.type-alias` |
| Method | `func (s *Server) Run() {}` | Yes, owned by `Server`. | List | `go.mem.receiver-methods` |

## Uses

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A method call on a variable of a declared type | `var s Server; s.Run()`, `func f(s *Server)` | A list of every `Run`, with `Server`'s first. Never a jump. | List | `go.mem.receiver-methods` |
| A method call on a variable set with `:=` | `t := NewServer(); t.Run()` | A list of every `Run`, in no particular order of type. | List | `all.mem.member-access-lists` |
| A field | `s.addr` | A list, even with one candidate. | List | `all.mem.member-access-lists` |
| A key in a struct literal | `addr := "y"; s := &Server{addr: addr}` | Jump to `Server.addr`, never the local, for an anonymous struct, a struct type of this package or of another package the imports resolve, a type defined over one (`type State terminalState`), and an element literal of a named slice, array or map type, nested or not (`Rows{{name: name}}`). Where build tags give a package several types named `Server`, a file that declares one uses its own. Elsewhere two struct twins with the key give a list, a struct twin beside a defined-type twin jumps to the struct's field, or gives a list when the other leads to a field in another package, and two defined-type twins jump through whichever file comes first. An embedded field's key jumps to the type of that name in the struct's package. The key of an embedded type from another package, and of a field promoted from an embedded struct, gets a list of every field and type of that name; an embedded `error` gets nothing. A key in a map, slice or array literal, including a named map type, a slice or map of structs, and an element literal that leaves its type out, is read as any other name. | Works | `go.def.struct-literal-key` |
| A key in the literal of a map, slice or array type declared inside a function | `type byKey map[int]struct{ key int }`, then `byKey{key: …}` | Read as any other name, as for such a type declared at package level. An element literal's key jumps to the element struct's field. | Works | `go.def.struct-literal-key-local-type` |
| A key in the literal of such a type that shares its name with another function's local struct | `type T map[int]int; T{key: 1}`, with `type T struct{ key int }` in another function | Jumps to that struct's field, or gives a list when there are several, instead of answering as any other name. | Wrong, to fix | `go.def.struct-literal-key-local-name-clash` [#480](https://github.com/JosephWest2/review_master/issues/480) |
| A key in the literal of a type the index does not see | `http.Server{Addr: addr}`, a type from another module of the repository, or a package imported by a path ending in `/vN` (`caddy.CustomLog{BaseLog: l}`) | Another package's field is exported, so a capitalised key gives a list of every field and type of that name, or nothing; never a local, parameter, function or variable. That includes a capitalised constant used as a map key, as in `cache.Indexers{PodNodeNameKeyIndex: f}`. A lower-case key is a map key, as in `http.Header{key: v}`, and is read as any other name, except in a cgo literal (`C.struct_pair{b: 1}`), where it is a C field and gets the capitalised key's answer. | List | `go.def.struct-literal-key-unseen-type` |
| A key in a type alias's literal | `type A = B`, then `A{name: name}` | Jump to the field of the struct the alias stands for, as for a defined type: also through another alias, an anonymous struct, a generic instantiation (`type IntBox = Box[int]`), an imported type and an alias declared in a function. An alias of a type the index does not see gets that type's answer. | Works | `go.def.struct-literal-key-alias` |
| A key in a type alias's literal, in a file the grammar misreads | A function's scope ends early at a parse error, such as `[...]byte("…")`, which does not compile | The key can follow a local type of that name from another function. | Wrong, to fix | `go.def.struct-literal-key-alias-misparsed` [#452](https://github.com/JosephWest2/review_master/issues/452) |
| A name inside Go 1.26's `new(expr)` | `new(int64(base) + 1)`, `new(count)`, `new(archive.Uncompressed)`, `new(func(err error) { … })` | The same answer as anywhere else in the function, and the rest of the file is read normally. | Works | `go.def.new-expression` |
| A function's own name, shared by a parameter or named result | `func tag(tag string)`, `func versions() (versions []string)` | Never the parameter or result: a jump to the function. | Works | `go.def.declaration-name-vs-variable` |
| A field's or method's own name, shared by a package-level name | `Action Action` in a struct, `func (a Action) UniqueKey() UniqueKey`, `url *url.URL` | Never a jump to the type, function or import: the list every field or method declaration gives, of every member of that name with other names spelled the same, sometimes the type first. The type in `Action Action`, a literal key and a selector answer as any other use. | Works | `go.def.member-name-vs-package-name` |
| A method promoted from an embedded struct | `type Server struct{ Base }`, `s.Hello()` | A list. | List | `all.mem.member-access-lists` |
| A method call on an interface value | `func f(r Runner) { r.Go() }` | A list. | List | `all.mem.member-access-lists` |

## Imports

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| An import of the file's own module | `import "example.org/project/lib"; lib.Find()` | Jump to `Find` in `lib/` of the module whose `go.mod` is nearest the file, not in a directory with a `go.mod` of its own. Several give a list. A `go.mod` with no `module` line, or none above the file, falls back to the root module's path. | Works | `go.imp.module-path-from-root-go-mod` |
| A module the file's `go.mod` replaces with a directory | `replace example.org/api => ../api`, or a nested module's `replace` of a root package with its own copy | Jump into that directory, as for the file's own module. A replacement by another module or a directory outside the repository is an outside answer. A line for one version applies only when the `go.mod` requires that version; otherwise the line for every version does. Where no line applies, a list, as for a required module below. Also a list where another module of the same `go.work` requires a different version. | Works | `go.imp.module-replace-directory` |
| A package under `vendor/` | `vendor/modules.txt` lists `github.com/pkg/errors`, then `errors.Wrap(err, "x")` | Jump into the copy, also for a replaced module and between vendored packages. As in Go, `vendor/` counts beside the `go.work` that uses the file's module, or else beside the file's `go.mod`, when `modules.txt` was written for that one (`go work vendor` or `go mod vendor`) and its `go` line says 1.14 or later. Flags such as `-mod=mod` are not known. | Works | `go.imp.vendored` |
| A replaced module, with a `vendor/` beside the `go.mod` or `go.work` that applies, whose `modules.txt` is missing or does not list the package | `replace example.org/api => ./api` with `vendor/example.org/api` | A list of the declarations in the directory and in the vendored copy. | List | `go.imp.module-replace-vendored` |
| A module in the same `go.work` | `use ( . ./tools )`, then `import "example.org/tools/gen"` | Jump into the directory the nearest `go.work` uses, when it uses the file's module too, whatever the file's `go.mod` requires or replaces. A list when two used directories declare the module, or the `go.work` itself replaces it with another directory. | Works | `go.imp.module-in-workspace` |
| A required module that a `go.mod` in the repository declares | `require example.org/tools v1.2.0` with `tools/go.mod` in the repository | The go command builds a download, which may differ, so a list of the package in every module of the repository that declares the path. | List | `go.imp.module-copy-in-repository` |
| An import with no root `go.mod` | `import d "dep"` | Jump when the path names a directory of `.go` files, otherwise an outside answer. | Works | `go.imp.no-go-mod-directory-match` |
| Any other import | `fmt.Println`, a copy under `vendor/` that `modules.txt` does not list | An outside answer, also for modules that are in the repository. † | Gap, to fix | `go.imp.outside-module` [#334](https://github.com/JosephWest2/review_master/issues/334) |
| The name of an imported package | `archive` in `archive.Gzip`, `*archive.Reader` or `import archive "…"` | Jump to the import in the same file, for a package in the repository, the standard library and any other. The card says "External" for a package that is not in the repository, and for one in it that its import does not resolve to ([#334](https://github.com/JosephWest2/review_master/issues/334)). *Where used* lists the uses of that import in the file. A local, parameter or receiver of that name hides it. | Works | `go.imp.package-name` |
| A package whose name is not its last path segment | `import "gopkg.in/yaml.v3"; yaml.Unmarshal(b, &v)` | The name in the `package` clause of the imported directory, or of its copy under the root `vendor/`, then a jump or an outside answer as for any import. A `package main` file beside the package and `_test.go` files do not count; a directory with two other package names keeps the last segment. For a directory not in the repository, also the name the go command assumes from `.../x/v2` and `gopkg.in/x.v3`, unless another import of the file or a declaration of the package has it. Other paths, such as `go-isatty`, keep the last segment, so a list or nothing, also for the package name itself. | Works | `go.imp.package-name-from-path` |
| Dot and blank imports | `import . "gomega"` `Expect(x)` | Not followed: a jump to a same-package name if there is one, otherwise a list or nothing. † | Not supported | `go.imp.dot-and-blank-imports` |

## Reference cards

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Predeclared identifiers | `var _ = len(xs)`, `error`, `nil`, `iota` | A card for 42 names. Any `func min` or `len` method anywhere in the repository gives a list instead. | Gap, to fix | `go.card.predeclared` [#335](https://github.com/JosephWest2/review_master/issues/335) |
| A predeclared type as the operand of `new` or `make`, or the one type argument of a call | `new(string)`, `make(int)`, `ptr.To[int64](n)` | The card the type gets in any other type position, and none where a field of its name is in the package, as there (#335). | Works | `go.card.predeclared-type-operands` |
| Names that hide a predeclared one in a scope | `switch len := x.(type)`, `type Pair[len, cap any] struct{}` | No card inside that scope. | Works | `go.card.case-and-type-parameter-shadows` |

## Documentation on hover

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Compiler and lint directives | `// Reads.` `//go:noinline` `func read() {}` | Skipped: the card shows "Reads.". | Works | `go.doc.directives` |
| Members of a `const`, `var` or `type` group | `// Group.` `const (` `read = 1` `)` | Each member shows only its own comment, so `read` gets no text here. | Works | `go.doc.group-members` |

## Highlighting

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Go source | `func f() int { return 42 }` | Coloured. | Works | `go.hl.upstream-query` |
