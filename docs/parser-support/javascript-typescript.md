# JavaScript and TypeScript

JavaScript, JSX, TypeScript and TSX are one family: a `.ts` file can import from a `.js` file.
Variables, functions, classes, parameters, catch parameters and destructuring patterns are
recognised with their real scopes, and a use jumps to the visible declaration. TypeScript
interfaces, type aliases, type parameters, abstract classes, enums and namespaces are recognised
too. A mapped type binds its key inside the mapping. In `T extends Array<infer U> ? U : T`,
the first `U` declares the name used in the true branch.

`this.m()` inside a `class` declaration jumps to the member, unless something writes `this.m`
or the member is inherited, which gives a list. Any other method call is a list. A TypeScript
type annotation (`s: Searcher`, `s?: Searcher`) puts that class's methods first. A variable set
by `new Searcher()` does not. `N.x` and `Color.Red` jump to the namespace or enum member. If a
local hides the namespace or enum, the reader offers ordinary member candidates when available.
Where used includes both occurrences of `Red` in `let c: Color.Red = Color.Red`. Named,
default and namespace imports from relative paths jump, through export lists and chains of
re-exports. A package import can reach a direct export of a local `declare module "pkg"`. Any
other gives an outside answer, or a list when the repository declares the name. For a package
the reader cannot locate, `ns.T` in a type uses ordinary lookup for `T`, but never finds a type
parameter or another package's import. `tsconfig` path aliases give a list, the name only or nothing.

A relative `require` uses `..`, `.`, `../` or `./`. The reader checks the exact file, then
`.js`, `.json` and `.node` before a directory's `index.js`. A directory with a `package.json`
stops this search because the reader does not read the manifest. A skipped source file makes
cross-file answers best matches.

The reader follows one top-level `module.exports =` of an object with plain, distinct keys,
a name, a function, a class or a literal relative `require`. A property assignment may add a
key once, at top level, on `exports` or `module.exports`. Only the latter can add to a replacement.
A forwarded module must stand alone. Spreads, computed keys, deletes, aliases of the export
object and other uses of it stop this lookup, except for a conventional `__esModule` marker.

The new jump needs a unique top-level binding and no other indexed write to the same key,
even on a different receiver. Escaped identifiers, the wrapper’s `arguments`, or a changed
loader also stop it. In these cases ordinary lookup still applies. It can jump to an existing
`exports.a =` assignment even if a later write changed its value.

For `module.exports = {b: c}`, Where used on `c` includes calls through `m.b()` and renamed
bindings. The list is syntactic. It includes unresolved members of imported modules spelled
`b`, including calls through object spreads, and leaves out jumps to another declaration.

Wrong today: Where used misses the uses through a renamed re-export.

On this page: [Declarations](#declarations), [Uses](#uses), [Imports and exports](#imports-and-exports), [Reference cards](#reference-cards), [Documentation on hover](#documentation-on-hover), [Highlighting](#highlighting).

## Declarations

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Function declaration | `function helper() {}` then `helper();` | Yes. A call in the same file jumps to it. | Works | `all.def.lexical-scope-jump` |
| `let` and `const` | `const run = () => value; const value = 1;` | Yes, for the whole block, so a closure written before the declaration sees it. | Works | `js.def.block-scope-let-const` |
| `var` | `if (ok) { var v = 1; } return v;` | Yes, for the whole function, script, module or static block. | Works | `js.def.var-function-scope` |
| Declarations in `switch` cases | `switch (value) { case 1: let value = 2; }` | The cases share one block, and the value being switched on is outside it. | Works | `js.def.switch-case-scope` |
| Named function and class expressions | `const s = function read(next = read) {}` | The name is visible only inside the expression. | Works | `js.def.named-expression-private` |
| Parameters, catch parameters and destructuring | `catch ({message = fallback}) { log(message); }` | Yes. A default value refers to the outer name. A signature's parameter is named in that signature only. | Works | `js.def.parameters-catch-patterns` |
| Rest parameter, `for…of` variable and arrow function | `function sum(...nums) { for (const n of nums) … }`, `const double = (v) => v * 2;` | Yes. A use jumps to it. | Works | `js.def.parameters-catch-patterns`<br>`js.def.block-scope-let-const` |
| A class used with `new` | `function c(Model) { return new Model(); }` | `Model` is looked up as a value, so a parameter or local can win. TypeScript types are skipped for calls. | Works | `js.def.constructor-is-a-value` |
| Methods, fields and object keys | `const o = { read() { return read(); } }` | Members, not variables: the bare `read()` jumps to the outer `read`. | Works | `js.def.members-do-not-bind-bare-names` |
| Members added by assignment | `X.prototype.m = fn`, `obj.m = () => …`, `exports.m = …`, object-literal methods | Yes, as members of the object on the left. They appear in lists. | Works | `js.mem.prototype-and-object-member-declarations` |
| A plain object-literal property | `const cfg = { port: 1 }; cfg.port;` | No. `cfg.port` gets nothing. | Gap, to fix | `js.mem.object-literal-properties` [#360](https://github.com/JosephWest2/review_master/issues/360) |
| TypeScript interfaces, type aliases, type parameters and signatures | `interface Box<T> { get(): T }` | Type uses jump, including parameters with `in`, `out`, `in out` or `const`. A type parameter cannot supply a namespace or a value in `typeof`. Signature members appear only in lists. | Works | `ts.def.type-level-declarations` |
| TypeScript abstract class | `abstract class Base {}` then `extends Base` | Yes. `this.size()` inside it behaves as in any class. | Works | `ts.def.abstract-class-not-a-definition` |
| TypeScript enum member | `enum Color { Red }` then `Color.Red`, also as a type | Yes, through imports too. A member named by a string (`'a-b' = 1`) is not. † | Works | `ts.def.enum-members-not-definitions` |
| Declarations sharing a name | `interface Box {} class Box {}` then `let b: Box` | Not merged. A list in a type position, a jump to the class or function in a call. A namespace merged with a class, function or enum adds its members (`Box.x`), and `Box` goes to the other declaration. † | List | `ts.def.declaration-merging` |

## Uses

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A JSX attribute name | `function f(title) { return <Card title={title} />; }` | A list of fields and methods named `title`, such as a props interface's, or nothing. Never the parameter: the component's prop is not looked up. | Gap, to fix | `js.def.jsx-attribute-name` [#425](https://github.com/JosephWest2/review_master/issues/425) |
| The key of a renamed destructuring property | `const { name: label } = opts; const name = 1;` | A list of fields and methods named `name`, or nothing. Never the local. | List | `js.def.destructuring-key` |
| `this.m()` inside a class declaration | `class A { m() {} run() { this.m(); } }` | Jump to the member, instance or static. A list when there are several. Arrow functions and computed keys see the outer `this`. | Works | `js.mem.this-in-class-declaration` |
| `this` anywhere else | `const C = class { m() { this.n(); } }`, object methods | A list, same file first. | List | `js.mem.this-outside-class-declaration` |
| A field assigned in the class | `constructor() { this.size = 1 }` then `this.size` | A list instead of a jump, for every read of `this.size` in the class. | List | `js.mem.this-field-assignment-lists` |
| A method that something replaces | `this.m = …`, `X.prototype.m = …` for a class `X` | A list with the original and the replacement. | List | `js.mem.this-method-replacement` |
| A class with a computed key | `[key] = …` in the class body | Every public `this.x` on that class gives a list. | List | `js.mem.computed-class-key` |
| An inherited method | `this.baseMethod()`, `super.m()` | A list. `extends` is not followed. | List | `js.mem.inheritance-not-followed` |
| A private member | `this.#x` | Jump. | Works | `js.mem.private-names` |
| A method call on a variable with a type annotation | `function run(s: Searcher) { s.reset(); }`, `s?: Searcher` | A list of every `reset`, with `Searcher`'s first. Never a jump. | List | `ts.mem.type-annotation-orders-list` |
| A method call on a variable set by `new` | `const t = new Searcher(); t.reset();` | A list of every `reset`, in no particular order of class. | List | `all.mem.member-access-lists` |
| A static method of an imported class, and a getter | `Searcher.create()`, `s.size` | A list. | List | `all.mem.member-access-lists` |
| A member of a TypeScript namespace | `export namespace N { export const x = 1; }` imported, then `N.x` | Jump, also through `import * as ns`, nested and dotted namespaces (`namespace a.b`) and in a type. A file with a parse error, or an import through `export *` from a package, gives a list. | Works | `ts.mem.namespace-members` |
| A member of a `require`d module that is written to | `api.read = patch; api.read()` | A list with the local replacement. Other members still jump. | List | `js.mem.require-member-writes` |
| Members written through `Object.assign` and similar | `Object.assign(api, { read })`, `defineProperty`, `Reflect.set`, `call`, `apply`, `bind` | A list with the replacement for the affected names. | Works | `js.mem.computed-call-writes` |
| Members written through an alias of a helper | `lib.js`: `exports.run = …`; `a.js`: `const assign = Object.assign; assign(lib, {run(){}}); lib.run()`, or `Object.assign.bind(null, lib)` | A list with the export and the replacement, for a `const`, `let` or `var` alias declared earlier in the same statement list or an enclosing one, not under `export`. A bound helper's list holds the replacement when the keys are passed at the call; keys bound in the initializer (`Object.assign.bind(null, lib, { run })`) give a list of the export alone. An inner name that shadows the alias, or a reassigned alias, gives a list where the jump was right. | Works | `js.mem.untracked-writes` |
| Where used, through an import alias | `import {a as b}` | A use of `b` is listed among the uses of `a` wherever go to definition on it jumps to `a`. Where used on `b` adds every use spelled `a`. | Works | `js.ref.import-alias-uses-missed` |
| Where used, through a renamed re-export | `export {a as b}`, `export {a as b} from`, `export {default as b} from` | The uses of `b` are missing from the uses of `a`, and nothing marks the list as incomplete. So are aliases of an overloaded or merged declaration, which get a list. | Wrong, to fix | `js.ref.alias-uses-without-jump` [#433](https://github.com/JosephWest2/review_master/issues/433) [#436](https://github.com/JosephWest2/review_master/issues/436) |

## Imports and exports

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Named import from a relative path | `import {Work as Alias} from '../dep'` | Jump to the exported declaration, including `index` files and `./x.js` meaning `x.ts`. A list when several files match. | Works | `js.imp.relative-named-import` |
| Namespace import | `import * as ns from './a'` then `ns.read()` | Jump. A package with no local declaration can give an outside answer. | Works | `js.imp.namespace-import` |
| Type-only import | `import type {A} from './a'` | Jump, as for a named import. † | Works | `js.imp.type-only-import` |
| Default import from a relative path | `import make from "./m"; make()` | Jump to what `m` exports as `default`: `export default function make`, `export default make`, or `m` itself for an anonymous default. Where used on the declaration lists the uses of every local name. A named import of a declaration exported only as the default gives a list. | Works | `js.imp.default-import-relative` |
| An export list | `function read(){} export { read };` then `import {read} from './a'` | Jump, also to `write` for `export { write as save }`. A name the module declares and does not export gives a list. | Works | `js.imp.export-clause-not-exported` |
| Re-exports and barrel files | `export * from './a'`, `export {a, default as b} from './a'`, `import {a} from './a'; export {a}`, then `import {a} from './index'` | Jump along a chain of up to 32 re-exports, which may loop. `export * as ns from` jumps to the module. A list when two `export *` supply the name, when an `export *` on the way leaves the repository, or when a module on the way is too large to read in full: a longer chain, over 1,024 export entries, or over 20,000 names gathered through `export *`. | Works | `js.imp.reexport` |
| A name re-exported back into the module at the start of a cycle | `a.ts`: `export * from './b'; export const a = 1`, `b.ts`: `export {a as b} from './a'`, then `import {b} from './a'` | Nothing, where TypeScript finds `a`. Through `b.ts` it jumps. | Gap, to fix | `js.imp.reexport-cycle-named` |
| Package import | `import {x} from 'pkg'` | A direct ambient export can give a jump. Otherwise a list or an outside answer. The original name before `as` can give nothing. | Limit | `js.imp.bare-package` |
| `tsconfig` path alias | `import {a} from '@/lib/a'` | A list, or the name only. A renamed import from `@app/x` gets an outside answer. † | Gap, to fix | `ts.imp.paths-alias` [#332](https://github.com/JosephWest2/review_master/issues/332) |
| Dynamic import | `const m = await import('./x'); m.read()` | `m` jumps to the local. `m.read` gives a list. † | Gap, to fix | `js.imp.dynamic-import` [#345](https://github.com/JosephWest2/review_master/issues/345) |
| A path containing `from` | `import { fromEnv } from "./fromEnv"; fromEnv();` | A list with the right target, not a jump. | Gap, to fix | `js.imp.from-inside-module-path` [#325](https://github.com/JosephWest2/review_master/issues/325) |
| Comments and mixed forms in an import | `import { a, // note`, `import x, * as ns from`, `import x = require()` | The affected names get a list or the name only. † | Gap, to fix | `js.imp.textual-clause-parsing` [#325](https://github.com/JosephWest2/review_master/issues/325) |
| `require` bound to a name | `const api = require('./dep'); api.read()` | Jump to `exports.read`. An outside answer for a package. | Works | `js.imp.commonjs-require-binding` |
| A `require` binding that changes | `let api = require('./dep'); api = o; api.read();` | A list. | List | `js.imp.require-binding-validity` |
| Destructured `require` | `const {read, write: save} = require('./dep'); read()` | Jump to what `dep` exports, as for an ES import. The local line for a package, `let` or `var`, a shadowed or reassigned loader, a `require` inside a function or block, and a default value. | Works | `js.imp.commonjs-destructured-require` |
| CommonJS export forms | `module.exports = {a, b: c, m() {}}`, `= require('./x')`, `= fn`, `= class {}` | Jump through the forms above. Otherwise keep the ordinary local binding, member jump or list. | Works | `js.imp.commonjs-export-shapes` |
| A CommonJS export of another name | `exports.a = b`, `exports.a = require('./x').b`, `defineProperty(exports, 'a', …)` | Jump to the `exports.a =` line, not to `b`. `defineProperty` is not read: the local line. † | Gap, to fix | `js.imp.commonjs-export-values` [#596](https://github.com/JosephWest2/review_master/issues/596) |

## Reference cards

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| ECMAScript globals | `const value = Math;` | A card for 25 globals, from `Array` to `WeakSet`. `globalThis`, `parseInt`, `console` and typed arrays get nothing. | Limit | `js.card.globals` |
| A global inside an assignment target or import | `a[Math.floor(i)] = v; Math.max(1, 2)` | No card for that name anywhere in the file. † | Limit | `js.card.assignment-and-import-targets` |
| An undeclared loop variable | `for (Map of xs) { new Map(); }` | No card for that name in the file. | Works | `js.card.loop-assignment-targets` |
| A TypeScript namespace with a global's name | `namespace Map { export const x = 1 }` | No card for `Map` inside it. | Works | `ts.card.namespace-names` |
| A namespace reopened in the same file | two `namespace N { … }` blocks | Exports of one block withhold cards in the other. | Works | `ts.card.reopened-namespace-exports` |
| An export with a global's name | `export { own as Math }; Math.max(1, 2)` | No card on the exported name, a card on the real use. | Works | `js.card.export-aliases` |

## Documentation on hover

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Licence banners | `/*! Lib v2.5.1, (c) 2026 X, MIT */` | Not shown. Banners without a year, `(c)` or licence name are shown as text. | To be removed | `js.doc.notice-preserved-banner` [#341](https://github.com/JosephWest2/review_master/issues/341) |
| Lint and type-check comments | `// eslint-disable-next-line`, `// @ts-ignore`, `// prettier-ignore` | Skipped, so the doc above shows. `// biome-ignore` and `/* global */` are shown as text. | Limit | `js.doc.lint-directives` |
| File pragmas | `/** @jsxImportSource preact */`, `@flow` | Skipped. | To be removed | `js.doc.file-pragmas` [#340](https://github.com/JosephWest2/review_master/issues/340) |
| TypeScript triple-slash directives | `/// <reference types="node" />` | Skipped in `.ts` and `.tsx`, shown as text in `.js`. | Works | `ts.doc.triple-slash-directives` |
| A comment after `export default` | `/** Outer. */` `export default` `// Nearest.` `function read() {}` | The nearest comment. | Works | `js.doc.export-and-default` |
| A decorated exported class | `/** Outer. */` `export default @sealed` `class read {}` | The nearest comment, across the decorators. | Works | `js.doc.decorated-exported-class` |
| Several variables in one statement | `const a = 1, b = 2` | The comment above describes `a`. `b` shows only a comment after its comma. | Works | `js.doc.each-variable-declarator` |

## Highlighting

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| `.js` and `.jsx` | `function f(a) { return <b>{a}</b>; }` in `x.js` | JSX is coloured in `.js` files. Parameters are coloured as plain variables, unlike in `.ts`. † | Limit | `js.hl.query-composition` |
| TypeScript and TSX | `function f(console: Log, out = console) {}` | Coloured, with parameters marked as parameters and the default `console` as a variable. | Works | `ts.hl.query-composition`<br>`ts.hl.parameter-query-patch` |
| A local that shadows a built-in | `function load(require) { require('x') }` | Ordinary colour across that scope. | Works | `js.hl.local-binding-masks-builtin` |
| Names in a re-export clause | `export {console as require} from 'tools';` | Ordinary colour in the clause. A later bare `require(...)` keeps the built-in colour. | Works | `js.hl.reexport-clause-not-builtin` |
| Syntax errors and `with` | `with (obj) { console.log(1); }` | No built-in colour in that range. | Works | `js.hl.uncertain-suppresses-builtin` |
