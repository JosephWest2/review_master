# Python

Functions, classes, variables, parameters, loop and `with` targets, `except` aliases, walrus
targets, comprehension variables and `match` captures are recognised, following Python's scoping
rules. A use jumps to the binding it sees. When a name is assigned more than once in a
function, a use gives a list of every assignment.

`self.x` jumps to a method, class attribute or `self.x = …` write of the enclosing class. Any
other method call is a list. A parameter annotated with the plain class name (`t: Widget`) puts
that class's methods first. A string annotation (`t: "Widget"`), a union (`t: Widget | None`)
and a variable set by `Widget()` do not. Imports from the repository root, from `src/`, and
relative imports jump, and `from pkg import sub` jumps to the file `pkg/sub.py`. Imports of
packages outside the repository give an outside answer, or a list when a Python file declares
the name. Names a package's `__init__.py` re-exports, and names from star imports, jump to their
declarations.

Wrong today: a default beside a type parameter (`[T = int]`, `def f[T](x: T = T)`), or a
method's type parameter named like a binding in its class, can jump to the wrong `T`.
`type X = …` aliases are not recognised. Built-in functions and types have reference cards.

On this page: [Declarations](#declarations), [Uses](#uses), [Imports](#imports), [Reference cards](#reference-cards), [Documentation on hover](#documentation-on-hover), [Highlighting](#highlighting).

## Declarations

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Function and class | `def helper(): pass`, `class Widget:` | Yes. A use jumps to it. | Works | `py.def.module-level-bindings` |
| Module-level variable | `x = 1` `print(x)` `x = 2` | Yes. A use sees only the bindings written before it. | Works | `py.def.module-level-bindings` |
| A name used inside a function before its module-level binding | `def read(): return ping()` then `from dep import ping` | The function sees later bindings too: a list of the earlier and later ones, or a jump when there is only a later one. | List | `py.def.closures-see-later-bindings` |
| Local variable assigned more than once | `y = 1` `if x: y = 2` `return y` | Every assignment counts for the whole function, so a use gives a list of all of them. One assignment jumps. | List | `py.def.function-wide-locals` |
| Parameter | `def get(ping=ping): return ping()` | Yes. The default value refers to the outer `ping`. | Works | `py.def.parameter-defaults-outer-scope` |
| Lambda parameter and nested function | `sq = lambda v: v * v`, `def inner(): …` inside a function | Yes. A use jumps to it. | Works | `all.def.lexical-scope-jump` |
| Comprehension variable | `[x for x in x if x]` | Yes, inside the comprehension. The first iterable refers to the outer `x`. | Works | `py.def.comprehension-scope` |
| `for` target | `for x, y in rows: pass` `return x` | Yes, also after the loop. | Works | `py.def.for-target-survives-loop` |
| `with … as` target | `with pair() as (a, *rest), open(a) as h:` | Yes, in and after the block. | Works | `py.def.with-target` |
| `except … as` | `except ValueError as exc: return exc` | Yes, inside the handler. | Works | `py.def.except-alias` |
| Walrus target | `if (m := rx.match(s)): use(m)` | Yes, in the enclosing function. | Works | `py.def.walrus` |
| `match` captures | `case Point(x=px): use(px)` | Yes. The keyword `x=` is not a binding. | Works | `py.def.match-capture-patterns` |
| Class body names | `rate = rate * 2` in a class | In execution order: before the first class binding, the module `rate`; after it, the class one. Methods skip the class body. | Works | `py.def.class-scope-execution-order` |
| A class name bound on one path only | `if flag:` `rate = 2` `total = rate` in a class | A list of the class binding and the module binding. | List | `py.def.class-conditional-binding` |
| `del` in a class body | `ping = 1` `del ping` `after = ping` | After `del`, a jump to the module binding. | Works | `py.def.class-del` |
| Bare annotation in a class | `rate: int` | Declares a field: `self.rate` jumps to it. A bare `rate` in the class refers to the module. | Works | `py.def.class-bare-annotation` |
| `global` and `nonlocal` | `count = 0` at module level; in a function `global count`, `print(count)`, `count = count + 1` | Yes. Every `count` in the function, assignment targets included, jumps to the module's `count`, except `count` in `from m import count`, which is what that import takes (see [A name on an import line](#imports)). In `import count` and `import m.count as count` it still jumps to the module's `count`. After `nonlocal`, to the enclosing function's binding. A global that no module-level statement binds jumps to the function's own assignment. | Works | `py.def.global-nonlocal-del` |
| `type` alias | `type Vector = list[float]` then `v: Vector` | No. Nothing, or a list of other `Vector`s. † | Gap, to fix | `py.def.type-alias-statement` [#348](https://github.com/JosephWest2/review_master/issues/348) |
| Type parameter | `class T: pass` then `def first[T](xs: list[T]) -> T` | Yes, on `def`, `class` and `type` statements. `T` jumps to the parameter inside the declaration and to the class `T` outside it. `T = TypeVar("T")` is an ordinary assignment. A method's parameters are not declared when its class binds the same name (`class A: T = 1` then `def m[T](self, x: T) -> T`): every `T` there jumps to the module's class `T`, as before ([#449](https://github.com/JosephWest2/review_master/issues/449)). | Works | `py.def.type-parameters` |
| Defaults beside type parameters | `class C1[T = int2]`; `def first[T](x: T = T)`; `class B[T]: global T` | A PEP 696 default declares its parameter, and `int2` in the default answers outside the list. The grammar reads such a list as an error ([tree-sitter-python#346](https://github.com/tree-sitter/tree-sitter-python/pull/346) adds defaults), so it is read as text; a name after a string or `#` in it is not read as a parameter. A function parameter's default `T` answers outside the type parameters. So does a `T` after `global T` in the function or class that declares `T`: in the whole function, and in the class's own scope, including its methods' annotations, defaults and decorators. Method bodies, lambda bodies, comprehension elements and nested class bodies in that class keep the type parameter. | Works | `py.def.type-parameter-defaults` |

## Uses

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| `self.x` | `self.get()` | Jump to the method, class attribute or `self.x = …` in the enclosing class. Several writes give a list. Not found in the class gives a list. | Works | `py.mem.self-members` |
| A method call on a parameter with a type annotation | `def f(t: Widget): t.draw()` | A list of every `draw`, with `Widget`'s first when the annotation is the plain class name. Never a jump. | List | `all.mem.receiver-hint-orders-list` |
| A method call with a string or union annotation | `def f(t: "Widget")`, `def f(t: Widget \| None)` | A list of every `draw`, in no particular order of class. | Gap, to fix | `py.mem.declared-type-spelling` [#327](https://github.com/JosephWest2/review_master/issues/327) |
| A method call on a variable set by a constructor | `w = Widget(); w.draw()` | A list of every `draw`, in no particular order of class. | List | `all.mem.member-access-lists` |
| A class attribute or method through the class | `Widget.count`, `Widget.make()` | A list, even with one candidate. | Gap, to fix | `py.mem.named-type-access` [#370](https://github.com/JosephWest2/review_master/issues/370) |
| A dataclass field or an `@property` | `p.x`, `p.norm` | A list. | List | `all.mem.member-access-lists` |
| A keyword argument | `connect(timeout=5)` | A list of other `timeout` declarations, never the called function's parameter, or nothing. † | Limit | `py.def.keyword-argument-names` |

## Imports

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Absolute import from the repository | `from pkg.sub import total` | Jump, when the module is at the repository root or under `src/`. | Works | `py.imp.root-and-src-packages` |
| Relative import | `from .dep import Remote` | Jump. Not found gives a list or nothing, never an outside answer. | Works | `py.imp.relative-imports` |
| A member through a module import | `import pkg.sub` `pkg.sub.total()` | Jump. `pkg.total()` after `import pkg.sub` gives a list. | Works | `py.imp.module-receiver` |
| Imports inside a function, and conditional imports | `try: from a import run` `except: from b import run` | An import applies to its own scope. Two competing imports give a list. | Works | `py.imp.local-class-and-conditional-imports` |
| A package outside the repository | `from requests import get`, `from functools import cache` | An outside answer, unless a Python file declares the name: then a list of unrelated declarations. | Limit | `py.imp.unresolved-absolute` |
| A submodule | `from pkg import sub` `sub.run()` | `sub` jumps to the file `pkg/sub/__init__.py` or `pkg/sub.py` (the package wins, as in Python), even an empty one, and `run` to its declaration there. A `sub` that `pkg/__init__.py` declares or imports wins, and its import is followed as a re-export. If that import does not settle it, as under `try` or through a star import that may bind `sub`, a list. `run` that the module re-exports is followed the same way; one it neither declares nor re-exports gives a list. | Works | `py.imp.from-import-submodule` |
| A name on an import line | `from a.b import c as d` | `a` and `b` name the modules `a` and `a.b` through an import of that same module, and otherwise get a list, nothing or an outside answer. `c` is what its own statement imports: the declaration or submodule `c` of `a.b`. When that statement finds neither, and `a.b` is at the root or under `src/` (`.py` or `.pyi`) or the import renames `c`, `c` gets a list of the files that declare `c`, or nothing when none does. It never gets an outside answer, which would be wrong or about the alias. Otherwise `c` answers as any other name does: outside when no file declares `c`, and a list when one does. Under `global` and `nonlocal`, `c` is still what its own statement imports. A module under another directory and a stub give a list or nothing. | Gap, to fix | `py.imp.import-line-names` [#432](https://github.com/JosephWest2/review_master/issues/432) |
| A name re-exported by `__init__.py` | `from django.db.models import Model` | Jump, following the package's imports and star imports through further packages, also for `models.Model` after `from django.db import models`. A name the package binds under `try` or `if`, more than once, or through a module outside the repository gives a list, or the answer the import gives without following it. When the package also has a submodule of that name, loading the submodule sets the name to it, whichever module loads it. So the import, or `pkg.name` on an imported package, is followed only when the package binds the name just by `from .name import name`, and not from a module the package can load up to that line: through imports at module level, in class bodies or in functions called at module level, or a module-level call of `__import__` or `importlib.import_module`; otherwise a list. A module loaded by a name no source spells, as through `exec`, `pkgutil`, a plugin loader or `__import__` inside a function, is not seen. | Works | `py.imp.package-reexport` |
| Star import | `from .helpers import *` `helper()` | Jump to a name the module lists in `__all__`, or without `__all__` binds without a leading `_`. An `__all__` made of literals, `+`, `+=`, `.extend`, `.append` and other modules' `__all__` is read; one built otherwise gives a list. A declaration after the star import wins where it has run. A built-in keeps its card unless a star import could supply the name, as one from outside the repository could. | Works | `py.imp.star-import-and-all` |
| A module with a `.pyi` stub | `m.py` and `m.pyi`, `from m import f; f()` | A list of both, never a jump. | List | `py.imp.stub-and-source-compete` |

## Reference cards

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Built-in functions, types and exceptions | `value = len(items)` | A card for 71 built-ins and 7 exceptions. `len` and `sum` also open their source. A same-named declaration anywhere in the repository gives a list instead. | Gap, to fix | `py.card.builtins` [#335](https://github.com/JosephWest2/review_master/issues/335) |
| `statistics.mean` and `statistics.median` | `import statistics as s; s.mean(xs)` | A card with the source. Other `statistics` functions give an outside answer. | Gap, to fix | `py.card.statistics` [#335](https://github.com/JosephWest2/review_master/issues/335) |
| Names that hide a built-in in a scope | `sum += 1`, `global sum`, `del sum`, `case sum:` | No card for that name: in its scope for `+=` and `case`, in the whole file for `del`, `global` and `nonlocal`. | Works | `py.card.binding-forms` |

## Documentation on hover

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Docstring | `def read(): 'Reads.'` | The docstring, preferred over comments. f-strings and byte strings are not docstrings. | Works | `py.doc.docstring` |
| `#` comments above | `class A:` `    # Reads.` `    def read(self): pass` | The comment, when it sits at the definition's column. | Works | `py.doc.comment-alignment` |
| Attribute and module docstrings | `RATE = 0.2` then `"""Tax rate."""` | Not read: nothing, or the comment above. † | Limit | `py.doc.attribute-docstrings` |
| Docstring sections | `:param x:`, `Args:` | Not formatted: the lines run together into one paragraph. † | Limit | `py.doc.docstring-fields-unformatted` |
| Encoding line | `# -*- coding: utf-8 -*-` above `def read(): pass` | Not shown. | To be removed | `py.doc.notice-encoding-declaration` [#341](https://github.com/JosephWest2/review_master/issues/341) |
| Tool comments | `# type: ignore`, `# noqa`, `# fmt: off` | Skipped, so the comment above shows. `# pylint: disable-next=` and `# fmt: skip` are shown as text. | Limit | `py.doc.tool-directives` |

## Highlighting

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Python source | `.py`, `.pyw` and `.pyi` files | Coloured. | Works | `py.hl.upstream-query` |
