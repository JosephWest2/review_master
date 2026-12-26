# Every language

These rules hold in every language the parser navigates, unless a language page says otherwise.

A name declared in an enclosing scope of the same file jumps to the innermost declaration. A name
the parser cannot settle gives a list of every declaration with that spelling in the language
family, best first. A method call or field access is a list, unless the receiver is `self`, `this`, or an
imported module or namespace. A declared type on the receiver only puts that type's members first. An import
that resolves in the repository jumps, and an import of an outside package says so.

The hover card shows the comment directly above a declaration, with notices such as licences and
generated-file headers left out. Built-in names in Rust, JavaScript, TypeScript, Python and Go
have reference cards. Files are recognised by extension, then by their first line.

Where used lists every use with the same spelling, so it includes unrelated names that are
spelled the same.

On this page: [Finding the declaration](#finding-the-declaration), [Imports](#imports), [Where used](#where-used), [Reference cards](#reference-cards), [Documentation on hover](#documentation-on-hover), [Highlighting and file detection](#highlighting-and-file-detection), [Large and unreadable files](#large-and-unreadable-files).

## Finding the declaration

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A name declared in an enclosing scope | `fn run(){ let local = 3; use_it(local); }` | Jump to the innermost declaration. Several in the same scope give a list. | Works | `all.def.lexical-scope-jump` |
| A name with no declaration in scope | `helper()` declared in other files | A list of every declaration with that spelling in the language family that suits the use, best first, at most 64. Even one candidate is a list. | List | `all.def.ranked-name-lookup` |
| What kind of declaration a use accepts | `Shape::Circle(1.0)` for a tuple variant | A call accepts functions, a type position types, and so on, which removes wrong candidates. The tuple-variant call gets nothing. | Gap, to fix | `all.def.role-kind-filter` [#321](https://github.com/JosephWest2/review_master/issues/321) |
| A member through a receiver other than `self` or `this` | `function run(x){ x.get(); }` | A list of every `get` in the family, never a jump by spelling. A receiver that is an import alias can jump. | List | `all.mem.member-access-lists` |
| A member through a receiver with a declared type | `def run(b: B): return b.get()` | A list with `B.get` first. Only some spellings of the type count; each language page says which. | List | `all.mem.receiver-hint-orders-list` |
| A member through `self` or `this` | `return self.get()` | Jump to the enclosing type's member in the same file. Several give a list. `cls`, Go receivers, and members that are inherited or in another file give a list. | Limit | `all.mem.self-receiver-owner` |
| A bare name that matches a method | `class A:` `def get(self): get()` | Not the method: members are not plain names. Imports are tried, then a list. † | Works | `all.def.class-members-not-lexical` |
| A name that might not be bound | `if (!(o instanceof String s)) return; use(s);` | A list of the possible and the certain candidates. | List | `all.def.uncertain-bindings-list` |
| A `goto` label | `goto done; … done: return;` | A jump to the label in the same function. | Works | `all.def.goto-labels` |
| A `break` or `continue` label | `function outer() {}` … `outer: for (;;) { break outer; }` | A jump to the label, never to a function, field or local of the same name. The next loop can use the same label. | Works | `all.def.break-continue-labels` |
| Which files see each other | a `.ts` file importing a `.js` export | JavaScript, JSX, TypeScript and TSX are one family, and C and C++ another. Every other language is on its own. Jumps and lists stay in the family. | Works | `all.def.language-families` |
| The position of the pointer | `fn main(雪:i32){ let 雪=2; use_it(雪); }` | The name under the pointer, counting characters. Nothing between names. | Works | `all.def.positions-in-scalars` |
| A very long name | a 600-byte identifier | Not a link. † | Works | `all.def.identifier-limits` |
| A file with syntax errors | `def f(:` `sum(xs)` | Navigation where the rest of the file can be read. No built-in cards anywhere in the file. | Works | `all.def.parse-errors-keep-navigation` |

## Imports

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| An import that resolves in the repository | `import {Remote} from './dep'` | Jump for one match. A list for several, or when a local or a conditional import competes. | Works | `all.imp.import-badges` |
| An import from outside the repository | `import {X} from 'pkg'` | An outside answer showing the import, for TypeScript and JavaScript packages, Python absolute imports, Rust `std`, `core` and `alloc`, Java and PHP, and Go outside the module. Never for C and C++. A declaration of the same name in the repository gives a list instead. | Limit | `all.imp.outside-answer` |

## Where used

| You ask for the uses of | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Any name | `f()` in `a.py` and `b.py` | Every use with the same spelling in the family, changed files first, 64 per page. Names spelled the same but unrelated are included. | List | `all.ref.name-based-uses` |
| A local | `fn f(value:i32){read(value);} fn g(value:i32){read(value);}` | The uses of that local only. | List | `all.ref.local-scope-narrowing` |
| A declaration with only one candidate | `type T = number; T(1); let x: T` | A call to a type, such as `T(1)`, is still listed. † | Limit | `all.ref.role-filter` |
| A name imported under another name | `import {Work as Alias}` then `Alias()` | Where used on `Work` lists a use of `Alias` wherever go to definition on it jumps to `Work`. Where used on `Alias` adds every use spelled `Work`. | Works | `all.ref.aliases-not-followed` |
| A name imported under another name, where go to definition does not jump | An import the index cannot resolve, an overloaded `Work` | A use of `Alias` that gets a list, nothing or an outside answer is missing from the uses of `Work`, and nothing marks the list as incomplete. In a tree with a skipped or omitted file the uses are missing too, but the list is marked incomplete. | Wrong, to fix | `all.ref.alias-uses-without-jump` [#436](https://github.com/JosephWest2/review_master/issues/436) |

## Reference cards

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A built-in name | `print(sum(xs))` | A card, when nothing in the repository declares that spelling and no import, local or syntax error could change it. A declaration of the same name anywhere gives a list instead. | Gap, to fix | `all.card.gate` [#335](https://github.com/JosephWest2/review_master/issues/335) |
| A built-in name hidden in one scope | Go `switch len := x.(type)` | No card inside that scope, a card outside. | Works | `all.card.shadow-sweep` |
| Built-ins with their source | `sum(prices)` | `sum`, `len`, `statistics.mean` and `statistics.median` open their Python source. | Works | `all.card.bundled-source` |
| C, C++, Java, C# and PHP | `strlen($s)` | No cards: a list of names spelled the same, or nothing. † | Not supported | `all.card.no-cards-for-other-languages` |

## Documentation on hover

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Comments directly above | `// Reads from disk.` above `function read() {}` | The nearest group of line comments, or one block comment. Without one, a card without text. | Works | `all.doc.leading-comment-group` |
| A blank line or code in between | `/** Reads. */`, a blank line, `function read() {}` | A card without text. | Works | `all.doc.blank-line-or-code-detaches` |
| A plain `//` group below a doc block | `/** Reads a bill. */` `// TODO: cache` `function read() {}` | The nearer group: "TODO: cache". Rust excepted. † | Limit | `all.doc.nearest-line-group-hides-block-above` |
| Decorators, annotations and attributes | `/** Old */` `@Test` `// Reads.` `void read() {}` | The comment nearest the declaration: "Reads.". | Works | `all.doc.decorators-and-attributes` |
| A comment after an attribute on its line | `/// Reads.` `#[derive(Debug)] // note` `struct Bill;` | A card without text, although a doc comment exists. | Limit | `all.doc.trailing-comment-on-attribute-line` |
| A very long doc comment | a 100-line doc comment, in any language | Its first lines. With more than about 1,000 comment lines directly above the declaration, whether or not they belong to the doc comment, a card without text. | Works | `all.doc.walk-limit-64` |
| A comment after a declaration on the same line | `var Timeout = 3 // seconds`, `Timeout int // seconds` | Never documentation. A variable's line shows it as part of the signature. | Gap, to fix | `all.doc.trailing-same-line-comment` [#312](https://github.com/JosephWest2/review_master/issues/312) |
| Lines starting `#!` or `////` | `/// Reads.` `//// note` `fn read() {}` | They end the comment: a card without text when nearest. | Works | `all.doc.shebang-and-quad-slash-stop` |
| Which declarations get text | `// retry once` above `let n = 3;` | Every kind, locals included. Parameters, labels and lifetimes get none, even with `@param`. † | Limit | `all.doc.kinds-documented` |
| Answers that show a card |  | A jump shows the signature and documentation. An outside answer for a built-in shows its reference card. Lists show no card. | Works | `all.doc.jump-answers-only` |
| Length |  | At most 320 characters, ending in `…`. | Works | `all.doc.excerpt-limit` |
| Layout |  | Line breaks, paragraphs and the indentation of examples are kept. | Works | `all.doc.reader-layout` |
| Block comments with `*` margins | `/**` ` * Reads.` | The margin is removed when every line has one, so `*p = 0;` in an example stays. | Works | `all.doc.block-star-margin` |
| Formatting | fences, `-` and `1.` lists, `#` headings, code spans, `{@code …}`, emphasis | Rendered. Links, URLs and HTML tags are shown as typed. | Works | `all.doc.markdown-blocks`<br>`all.doc.inline-markup` |
| `@param`, `@returns`, `@throws` | `@param [indent="  "] Spacing.` | Labelled rows. Other tags such as `@example` and `@see` are shown as typed. | Limit | `all.doc.param-return-throws-tags` |
| The signature line | `int` on one line, `read(void)` on the next | The source line where the name starts, coloured. A very long line is shortened. A declaration over several lines shows only that line. † | Limit<br>Works | `all.doc.signature-source-line`<br>`all.doc.signature-colouring` |
| Copyright, edit warnings and file tags | `// Copyright 2026 Example`, `/* DO NOT EDIT */`, `@license`, `@file`, `-*- mode -*-` | Not shown, so the card shows only the lines below, or no text. | To be removed | `all.doc.notice-copyright-line` [#341](https://github.com/JosephWest2/review_master/issues/341)<br>`all.doc.notice-edit-warning` [#341](https://github.com/JosephWest2/review_master/issues/341)<br>`all.doc.notice-file-tags-and-mode-lines` [#341](https://github.com/JosephWest2/review_master/issues/341) |
| Licences and generated-file notices | `// SPDX-License-Identifier: MIT`, `// Generated by build.rs`, a licence block | Not shown, with the generator's `source:` label and the lines of a known licence. A block with a copyright line inside is a notice too. | To be removed | `all.doc.notice-licence-phrases` [#341](https://github.com/JosephWest2/review_master/issues/341)<br>`all.doc.notice-multiline-licence` [#341](https://github.com/JosephWest2/review_master/issues/341)<br>`all.doc.notice-generated-file` [#341](https://github.com/JosephWest2/review_master/issues/341)<br>`all.doc.notice-generator-source-label` [#341](https://github.com/JosephWest2/review_master/issues/341)<br>`all.doc.notice-in-block-body` [#341](https://github.com/JosephWest2/review_master/issues/341) |

## Highlighting and file detection

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| File extension | `src/App.TSX` | The language for the extension, in any letter case. | Works | `all.hl.extension-detection` |
| Special file names | `Cargo.lock`, `Pipfile`, `.bashrc` | Navigation recognises seven names. `Makefile`, `Dockerfile`, `.env` and `go.mod` are [coloured](highlight-only.md), and `PKGBUILD` is plain text. | Not supported | `all.hl.special-filenames` |
| `#!` line | `#!/usr/bin/env -S python3.11 -u` | The language of the interpreter, when the extension is unknown. `ruby`, `perl` and `fish` are [coloured only](highlight-only.md#without-a-grammar), and `deno` and `bun` are plain text. | Works | `all.hl.shebang-detection` |
| Code embedded in another language | `<script>` in HTML, HTML around PHP, Markdown fences in source view | Not coloured. † | Gap, to fix | `all.hl.no-language-injection` [#337](https://github.com/JosephWest2/review_master/issues/337) |
| Kotlin, Swift, Ruby, Zig and Lua | `.kt`, `.swift`, `.rb`, `.zig`, `.lua` | [Colours](highlight-only.md) with no navigation. | Not supported | `all.hl.no-grammar-languages` |

## Large and unreadable files

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A large file or a long line | a minified bundle with a 40 KiB line | Over 1 MiB or with a line over 16 KiB: plain text with the reason, and no navigation. | Works | `all.hl.size-and-line-limits` |
| A file that takes too long | a deeply nested 900 KiB JSON file | Plain text with the reason, after half a second. | Works | `all.hl.deadline-and-capture-budget` |
| A file navigation skips | too large, too deep, too many names or imports, NUL bytes, a JavaScript call with too many alternatives, or more than half a second to parse | No navigation in that file. The footer says "Index incomplete" with the limit, and so do requests on its names. A file that ran out of time is read again after 1, 5 and 30 seconds and then more and more rarely, but at least every four minutes while the comparison is in use. Its names then come back in the open page, and a busy machine does not take them away again. A new snapshot always tries it. Definitions are marked "Index incomplete" when a skipped file can affect any step in the lookup, including a type or alias along the way. Fallback answers carry the mark for the whole language family. Where used is marked for the whole language family because aliases can hide the original name. Bytes that are not UTF-8 are read as replacement characters instead of skipping the file. The file still counts as skipped for these marks where such a byte can change how other lines are read: beside a backslash, brace or similar sign, as in Shift-JIS, GBK and Big5 text, or in code. | Works | `all.def.skipped-file-marks-side-incomplete` |
| An incomplete side | the index stopped at its [size cap](../budgets.md#index-size), or the snapshot left files out | "Index incomplete" is shown, and files after the cap have no navigation. Jumps through packages and imports become lists, and cards and outside answers are withheld, on the whole side. | Gap, to fix | `all.imp.incomplete-index-downgrades` [#336](https://github.com/JosephWest2/review_master/issues/336) |
