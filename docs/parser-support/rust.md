# Rust

Local bindings, parameters, patterns and closures are recognised, and a use jumps to the visible
binding. Top-level items (functions, structs, enums, traits, type aliases, modules, constants, statics,
variants and `macro_rules!` macros) jump within their file. From another file they jump when a
`use crate::…`, `self::…` or `super::…` path, or a `use` of another crate in the repository, leads to them, and otherwise give a list.

`self.m()`, `Self::f()` and `Self::MAX` jump to a member of the enclosing `impl` in the same
file. Any other method call or field access is a list. When the variable is declared with the
type's name (`t: &Widget`, `t: &mut Widget`, `let v: Widget`), that type's methods come first.
When the type is wrapped (`t: Box<Widget>`) or inferred (`let w = Widget::new()`), they do not. Qualified paths (`util::parse`, `Ticket::new`) and registry crates give a list or nothing.

Wrong today: `crate::` resolves against the wrong root in crates without `src/`. Macros are not expanded, and `mod` declarations and `#[path]` are not followed.

Reference cards cover `str::chars`, `Iterator::count` and the primitive types, and the card is
withheld wherever the crate could have replaced the standard library.

On this page: [Declarations](#declarations), [Uses](#uses), [Modules and use](#modules-and-use), [Reference cards](#reference-cards), [Documentation on hover](#documentation-on-hover), [Highlighting](#highlighting).

## Declarations

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| `let` binding | `let x = 1; let x = x + 1; use_it(x);` | Yes. A later `let` shadows an earlier one. | Works | `rust.def.local-bindings-and-sequential-let` |
| Parameter and closure parameter | `fn f(value: i32) { read(value); }` | Yes. | Works | `rust.def.local-bindings-and-sequential-let` |
| Generic type parameter | `fn f<T: Shape>(t: T) -> T` | Yes. `T` jumps to the parameter. | Works | `all.def.lexical-scope-jump` |
| `if let` and `while let` bindings | `if let Some(n) = next(n) { use_it(n) }` | Yes, in later conditions and the body. The initializer and `else` see the outer name. | Works | `rust.def.if-let-while-let-scope` |
| `match` arm bindings | `Some(n) if n > 0 => use_it(n),` | Yes, in the guard and the arm. | Works | `rust.def.match-arm-bindings-and-guards` |
| Or-pattern alternatives | `Ok(n) \| Err(n) => use_it(n)` | Each alternative binds, so a use gives a list of both. | List | `rust.def.or-pattern-alternatives-listed` |
| Destructuring patterns | `let Point { x, y: py } = p;` | Yes: tuple-struct, struct, shorthand, slice, reference and `@` patterns. | Works | `rust.def.destructuring-patterns` |
| A capitalised name in a pattern | `match v { LIMIT => 1, other => other }` | Not a new binding. It is looked up like any name: with `const LIMIT` in the file, it jumps to it, otherwise a list or nothing. | Works | `rust.def.uppercase-pattern-not-a-binding` |
| Item | `fn`, `struct`, `enum`, `trait`, `type`, `mod`, `const`, `static`, enum variants | Yes. A use in the same file jumps. From another file, a list unless a `use` path leads to it. | Works | `rust.def.items-and-owners` |
| Method or associated function in an `impl` or `trait` | `impl Ticket { fn price(&self) {} }` | Yes, owned by `Ticket`. | Works | `rust.def.items-and-owners` |
| `macro_rules!` macro | `macro_rules! sq { … } fn f() { sq!(2); }` | Yes. `sq!` jumps within the file, and gives a list from another file. † | Works | `rust.def.macro-rules-definitions` |
| Item inside an inline module | `mod m { pub fn g() {} } fn f() { m::g(); }` | Inside the module, yes. `m::g()` from outside gets nothing. | Gap, to fix | `rust.def.inline-module-items` [#349](https://github.com/JosephWest2/review_master/issues/349) |
| Items under `#[cfg]` | `#[cfg(unix)] fn imp() {} #[cfg(windows)] fn imp() {}` | Both are kept, so a use gives a list. `cfg` is not evaluated. | List | `rust.def.cfg-alternatives-listed` |
| Lifetime | `fn f<'s>(s: &'s str)` | `&'s` jumps to `<'s>` on the function, `impl` or type that declares it, not to the parameter `s`. Inside a macro call (`vec![s as &'s str]`) it is read as a plain name, so it can still jump to `s` or give a list. `'static` gets nothing. | Works | `rust.def.lifetimes` |
| Loop label | `let outer = 1; 'outer: loop { break 'outer; }` | `break 'outer` jumps to `'outer:`, never to `let outer` or a `fn outer`. | Works | `rust.def.loop-labels` |
| Items a macro creates | `bitflags! { struct Flags: u32 { const A = 1; } }` then `Flags::A` | No. Nothing, or a list of unrelated names spelled the same. † | Not supported | `rust.def.macro-generated-items` |
| A line starting `#! [` | `#! [allow(dead_code)] use shop::Ticket as str;` | Read as an inner attribute, so the items on that line are coloured and navigable. | To be removed | `rust.def.spaced-inner-attribute-recovery` [#340](https://github.com/JosephWest2/review_master/issues/340) |

## Uses

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A name inside a macro call | `assert!(xs.iter().any(\|x\| x.ok))` | Plain names jump. `x.get()` inside the macro gives a list. Closure parameters inside the macro jump. | Works | `rust.def.macro-arguments` |
| A method call on a variable of a declared type | `fn f(t: &Widget) { t.draw() }`, `t: &mut Widget`, `let v: Widget = …; v.draw()` | A list of every `draw`, with `Widget`'s first. Never a jump. | List | `rust.mem.method-call-on-typed-binding` |
| A method call on a wrapped type | `fn f(t: Box<Widget>) { t.draw() }` | A list of every `draw`, in no particular order of type. | Gap, to fix | `rust.mem.declared-type-spelling` [#327](https://github.com/JosephWest2/review_master/issues/327) |
| A method call on a variable of an inferred type | `let w = Widget::new(); w.draw();` | A list of every `draw`, in no particular order of type. | List | `all.mem.member-access-lists` |
| A field | `t.x` with `t: &Widget` | A list of every field `x`. | List | `all.mem.member-access-lists` |
| A field in a struct literal | `Widget { x: 1 }` | A list of every field `x`. | List | `all.mem.member-access-lists` |
| A field in a struct pattern | `let Widget { x: a, y } = w;` | A list of every field `x`, as in a struct literal. The shorthand `y` is the new binding. | List | `rust.mem.struct-pattern-fields` |
| A value in a struct literal | `Widget { x: v, y: name }` with parameters `v` and `name` | Each value jumps to the binding in scope, as in `x: x`, `x: x + 0` and the shorthand `y`. | Works | `rust.def.struct-literal-values` |
| A trait method called by path | `Shape::area(&w)` | A list. | Gap, to fix | `rust.imp.qualified-paths` [#321](https://github.com/JosephWest2/review_master/issues/321) |
| A call to a closure held in a variable | `let add = \|a: i32\| a + 1; add(2);` | Jump to the variable. | Works | `rust.def.local-bindings-and-sequential-let` |
| A function's own name, shared by a parameter | `fn seek(seek: i32)`, `fn fmt(&self, fmt: &mut Formatter)` | Never the parameter. A function jumps to itself. A method gives the list every method declaration gives. | Works | `rust.def.declaration-name-vs-variable` |
| A method's own name, shared by a module, function, type or macro in scope | `fn index(&self, i: Idx)` inside `mod index`, `fn helper(&self)` beside a free `fn helper()`, `impl W { fn W(&self) }` | Never the namesake: the list every method declaration gives, holding the method, sometimes after the namesake. | Works | `rust.def.method-name-vs-namesake` |
| A field's, variant's, or an `impl`'s associated type's or constant's own name, shared by a module, type or constant | `content: content::Content` inside `mod content`, `ExpansionKind(ExpansionKind)`, `type SerializeSeq = SerializeSeq<E>`, `const READABLE: u8 = READABLE` | Never the namesake: the list such declarations give, holding the declaration. | Works | `rust.def.member-name-vs-namesake` |
| A trait's associated type | `trait Serializer { type SerializeSeq: SerializeSeq; fn seq(&self) -> Self::SerializeSeq; }` | Its own name gives the list an `impl`'s gives, holding it. `Self::SerializeSeq` in the trait jumps to it, and a bare name there is the outer type. | Works | `rust.def.trait-associated-type-vs-namesake` |
| An associated type through a type parameter or a qualified path | `T::Item`, `<T as Base>::Item` | A list of every type of that name: the `impl`s' associated types and any struct, enum or alias. Never the trait's. | Gap, to fix | `rust.def.associated-type-through-a-type` [#445](https://github.com/JosephWest2/review_master/issues/445) |
| The associated type named in a binding | `impl Base<Item = Item>`, `dyn Base<Item = u8>`, `where T: Base<Item = Item>` | Jump to the trait's `type Item;` when the path is bare or `self::` and the same module declares the trait with that type; two such traits in one file give a list of both. A bare path in a function body finds only a trait declared in that body. Otherwise a list or nothing, which can include a type of the name in scope. | Works | `rust.def.associated-type-binding` |
| A binding inside a macro invocation or a `macro_rules!` body | `m!(Box<dyn Base<Item = Item>>)`, `impl Base<Item = $t>` | A jump to a type of the name in scope, not the trait's `type Item;`. | Wrong, to fix | `rust.def.associated-type-binding-in-macro` [#457](https://github.com/JosephWest2/review_master/issues/457) |
| A binding whose trait is declared in another module | `use crate::base::Base;` then `impl Base<Item = Item>`, `impl super::Base<Item = u8>` | A list or nothing, not the trait's `type Item;`. | Gap, to fix | `rust.def.associated-type-binding-across-files` [#445](https://github.com/JosephWest2/review_master/issues/445) |
| A type parameter of a struct, enum, trait or `impl`, at its own declaration | `struct Defer<F, R>`, `impl<T: Copy> Marker<()> for T` | A list of every declaration of that name in the tree, which can be cut before the declaration. | Gap, to fix | `rust.def.item-type-parameter-declaration` [#445](https://github.com/JosephWest2/review_master/issues/445) |
| `self` and `Self` | `self.b()`, `Self::new()`, `Self::MAX` inside an `impl` | Jump to the member of the enclosing type in the same file, or a list when several match. A member only in another file gives a list. † | Limit | `rust.mem.self-receiver` |
| A trait method on a generic or `dyn` value | `fn show<T: Display>(t: T) { t.fmt(f) }` | A list of every `fmt`, the trait's and every implementation's. † | Not supported | `rust.mem.trait-dispatch` |
| A qualified path | `util::parse(s)`, `Ticket::new(3)` | A list, even when a `use` names the module. A tuple variant call `Shape::Circle(1.0)` gets nothing. | Gap, to fix | `rust.imp.qualified-paths` [#321](https://github.com/JosephWest2/review_master/issues/321) |
| Where used, on any name | `let total = 1; total + 1` | Every use of the spelling in the Rust files, changed files first. A local lists only its own uses. Paths in `use` lines are listed too. | Works | `rust.ref.find-references` |

## Modules and `use`

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| `use crate::`, `self::`, `super::` | `use crate::dep::Remote; Remote(1);` | Jump when exactly one file matches (`dep.rs` or `dep/mod.rs` under the crate's root directory), otherwise a list. | Works | `rust.imp.use-crate-self-super` |
| `crate::` in a binary, example, test or bench | `src/bin/tool.rs`: `mod util; use crate::util::helper; helper();` | `crate::` names the target's directory by Cargo's default layout: `src/bin/`, `examples/`, `tests/` or `benches/`, or a directory under one that holds a `main.rs`. A directory with a `Cargo.toml` is a package; a `src/` with none beside it is a module, unless no `src/` on the path has one, when the outermost is the root. Any other directory under those four can be a crate of its own or a module of the targets beside it: a jump where only one reading finds the name, otherwise a list. `Cargo.toml` is not read, so a target with its own `path` is placed by its directory. | Works | `rust.imp.crate-root-of-binaries` |
| `crate::` in a crate with no `src/` directory | `[lib] path = "lib.rs"`; `a/b.rs`: `use crate::c::f; f();` | The call jumps to `a/c.rs` instead of `c.rs` at the crate root. | Wrong, to fix | `rust.imp.crate-root-outside-src` [#307](https://github.com/JosephWest2/review_master/issues/307) |
| `use` groups and aliases | `use crate::dep::{Work as Alias, Other};` | One level of braces and `as` work. A nested group drops the whole `use`: a list or nothing. † | Gap, to fix | `rust.imp.use-groups-and-aliases` [#321](https://github.com/JosephWest2/review_master/issues/321) |
| `use` inside a block | `fn f() { use crate::other::run; run(); }` | Applies inside the block only. | Works | `rust.imp.block-local-use` |
| `mod`, `#[path]` and `include!` | `#[path = "imp/unix.rs"] mod sys; use crate::sys::open;` | Not followed. A list or nothing. † | Gap, to fix | `rust.imp.module-path-conventions-only` [#320](https://github.com/JosephWest2/review_master/issues/320) |
| The standard library | `use std::io::Read;` | An outside answer showing the `use` line, for `std`, `core` and `alloc`. | Works | `rust.imp.std-core-alloc-outside` |
| A registry crate | `use serde::Serialize;` | A list of names spelled the same, or nothing. Never an outside answer. † | Limit | `rust.imp.external-registry-crates` |
| Another crate in the repository | `use sibling_crate::Thing;` | A jump to the `pub` item, or to a `#[macro_export]` macro at the crate's root for `name!` and the `use` line, when the crate is the package's own library or a `path` dependency, including `workspace = true` and `package =` renames. An import in an inline module answers only inside it, and `as _` binds no name. As without this: a name a nested `use` group can bind ([#321](https://github.com/JosephWest2/review_master/issues/321)), and a crate whose `Cargo.toml` is unreadable, a list or nothing. † | Works | `rust.imp.workspace-path-dependencies` |
| Glob import | `use super::*;` | A jump when exactly one glob can supply the name and nothing imported or declared by name shadows it. Globs are followed into modules in their own files; a module a macro or attribute can add items to may supply a name but never rules one out. Two globs that can supply it, or one that cannot be followed, give a list. A glob does not hide a primitive type's card. † | Works | `rust.imp.glob-use` |
| `pub use` re-export | `lib.rs`: `pub use model::Ticket;`, elsewhere `use crate::Ticket;` | A jump to the declaration, through chains of named and glob `pub use` and across crates. A name declared in two namespaces behind one name (a braced struct and a function) gives a list. A derive argument or an attribute names a macro, so it jumps only to a macro found; a bare name in a macro's tokens or a pattern is not followed. Both otherwise give the list they gave before. A module declared inside a macro call, as in `cfg_fs! { pub mod fs; }`, is followed; a crate root with `#[path]` is not. † | Works | `rust.imp.pub-use-reexport` |

## Reference cards

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| `chars()` on a string | `fn w(label: &str) { label.chars() }` | A card for `str::chars` when the receiver is a literal, or a name typed `&str`, `String` or `&String`, or set from a literal. | Works | `rust.card.str-chars` |
| `count()` after `chars()` | `label.chars().count()` | A card for `Iterator::count`. Withheld in a file that imports from anywhere other than the standard library. | Works | `rust.card.iterator-count` |
| Primitive types | `u32` | A card, unless the crate could replace the prelude. † | To be removed | `rust.card.primitive-type-gating` [#343](https://github.com/JosephWest2/review_master/issues/343) |
| Local names that hide a card | a local type `str`, `use … as str`, a trait import, `r#` spellings | No card. Nothing or a list instead. | Works | `rust.card.shadowing-trait-imports-and-spellings` |
| A crate that could replace the standard library | `#![no_std]`, a dependency named `core`, `[lib] name = "core"`, Rust 2015 `extern crate` | Cards withheld in that crate, or on the whole side. † | To be removed | `rust.card.no-std-prelude` [#343](https://github.com/JosephWest2/review_master/issues/343)<br>`rust.card.cargo-dependency-and-library-names` [#343](https://github.com/JosephWest2/review_master/issues/343)<br>`rust.card.edition-2015-root-imports` [#343](https://github.com/JosephWest2/review_master/issues/343) |
| A Cargo layout that cannot be checked | a missing `[[bin]]` file, an unseen workspace member, `.cargo/config.toml` `paths`, a symlink to a crate root | Cards withheld in the affected package, often on the whole side. Navigation is unchanged. † | To be removed | `rust.card.cargo-target-check` [#343](https://github.com/JosephWest2/review_master/issues/343)<br>`rust.card.cargo-workspace-and-local-packages` [#343](https://github.com/JosephWest2/review_master/issues/343)<br>`rust.card.cargo-config-redirects` [#343](https://github.com/JosephWest2/review_master/issues/343)<br>`rust.card.links-and-gitlinks` [#343](https://github.com/JosephWest2/review_master/issues/343) |
| Modules and `include!` files | `mod x;`, `#[path]`, `include!("x.rs")` | Followed for cards only: a card is withheld when a module or include is missing or could change the name. Navigation is unchanged. | To be removed | `rust.card.module-tree-model` [#343](https://github.com/JosephWest2/review_master/issues/343)<br>`rust.card.include-scope-model` [#343](https://github.com/JosephWest2/review_master/issues/343) |
| `include!` paths with escapes | `include!("rece\u{6_9}pt.rs");` | The path is read for cards. † | Works | `rust.def.escaped-path-recovery` |
| Very large crates | a very large crate | Every method and primitive card on the side is withheld. Jumps and lists are unchanged. | Works | `rust.card.budgets-make-the-side-uncertain` |

## Documentation on hover

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Doc comments | `/// Reads.` `// note` `#[inline]` `/// More.` `fn read() {}` | `///`, `/** */` and `#[doc]` lines combine in order: "Reads. More." | Works | `rust.doc.outer-docs-merge` |
| `#[doc = "…"]` | `#[doc = r#"Reads."#]` | The literal text, with escapes as typed. `include_str!` and `concat!` are not evaluated. | Works | `rust.doc.doc-attribute-literal` |
| Plain comments when there are no doc comments | `/* Cache. */` above `fn read() {}` | The plain comment: "Cache.". | Works | `rust.doc.ordinary-comment-fallback` |
| Inner doc comments | `//! Crate header` above `fn read() {}` | Not used for the function below. | Works | `rust.doc.inner-docs-excluded` |
| A licence line between the doc and the item | `/// Reads.` `// SPDX-License-Identifier: MIT` `fn read() {}` | The doc comment above it. | Works | `rust.doc.notice-skips-to-explicit-docs` |

## Highlighting

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Rust source | `fn f() { let x = 42; }` | Coloured. | Works | `rust.hl.upstream-query` |
