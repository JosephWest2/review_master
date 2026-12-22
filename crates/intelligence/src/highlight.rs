use super::*;
use tree_sitter::{QueryCursor, QueryCursorOptions, QueryCursorState, StreamingIterator};
mod locals;
mod sql;

/// A one-based, inclusive range of Unicode scalars and its capture name.
pub type Token = (usize, usize, &'static str);

/// A byte per source byte including line terminators. Only convert the
/// requested lines to wire tokens. No trees or source strings in this cache.
pub struct Styles {
    grammar: Grammar,
    names: &'static [&'static str],
    classes: Vec<u8>,
    starts: Vec<u32>,
}

impl Styles {
    fn new(
        grammar: Grammar,
        names: &'static [&'static str],
        classes: Vec<u8>,
        source: &str,
    ) -> Self {
        let starts = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(i, _)| (i + 1) as u32))
            .collect();
        Self {
            grammar,
            names,
            classes,
            starts,
        }
    }
    /// The grammar that coloured the file, which for a `.h` file is the
    /// one navigation reads it with.
    pub fn grammar(&self) -> Grammar {
        self.grammar
    }
    pub fn bytes(&self) -> usize {
        self.classes.capacity() + self.starts.capacity() * size_of::<u32>()
    }
    pub fn tokens(&self, line: usize, text: &str) -> Vec<Token> {
        let start = self.starts[line - 1] as usize;
        let styles = &self.classes[start..start + text.len()];
        let mut tokens = Vec::new();
        let mut last = 0;
        let mut first = 0;
        for (col, style) in text
            .char_indices()
            .map(|(i, _)| styles[i])
            .chain([0])
            .enumerate()
        {
            if style != last {
                if last != 0 {
                    tokens.push((first, col, self.names[last as usize - 1]));
                }
                last = style;
                first = col + 1;
            }
        }
        tokens
    }
}

impl Grammar {
    pub fn highlight(self, source: &str, deadline: Instant) -> Result<Styles, Limit> {
        if self == Self::Sql {
            return sql::highlight(source, deadline);
        }
        // The block grammar expects a line terminator on ATX headings.
        // Supply it only to the parser. Cells keep the original ending.
        let padded;
        let source = if self == Self::Markdown && !source.ends_with('\n') {
            padded = format!("{source}\n");
            &padded
        } else {
            source
        };
        let tree = self.parse(source, deadline)?;
        self.highlight_tree(source, &tree, deadline)
    }

    /// Highlights a `.h` file with the grammar navigation reads it with, and
    /// says whether that grammar is decided. See [`Grammar::header`].
    pub fn highlight_header(
        source: &str,
        deadline: Instant,
        quick: bool,
    ) -> Result<(Styles, bool), Limit> {
        let (grammar, tree, decided) = Self::header(source, deadline, quick)?;
        Ok((grammar.highlight_tree(source, &tree, deadline)?, decided))
    }

    fn highlight_tree(self, source: &str, tree: &Tree, deadline: Instant) -> Result<Styles, Limit> {
        let query = self.highlights();
        let names = query.capture_names();
        let mut classes = vec![0; source.len()];
        let mut cursor = QueryCursor::new();
        let mut check = |_: &QueryCursorState| progress(deadline);
        let mut captures = cursor.captures_with_options(
            query,
            tree.root_node(),
            source.as_bytes(),
            QueryCursorOptions::new().progress_callback(&mut check),
        );
        // Captures arrive in source order. Inner captures (e.g. escapes)
        // override the enclosing string. Bound work even for deeply nested input.
        let mut remaining = 8 << 20;
        let mut locals = None;
        while let Some((m, index)) = captures.next() {
            let c = m.captures[*index];
            // Spell-checking captures would paint over the colour another
            // capture gave the same node.
            let name = names[c.index as usize];
            if name == "spell" {
                continue;
            }
            let range = c.node.byte_range();
            if range.len() > remaining {
                return Err(Limit::Captures);
            }
            remaining -= range.len();
            if query
                .property_predicates(m.pattern_index)
                .iter()
                .any(|(property, positive)| property.key.as_ref() == "local" && !positive)
            {
                // Only the JS family uses this predicate. Build the mask
                // lazily, after the query's text predicates have matched.
                let bindings = match &locals {
                    Some(bindings) => bindings,
                    None => locals.insert(locals::Locals::collect(tree, source, deadline)?),
                };
                if bindings.contains(&source[range.clone()], range.start) {
                    continue;
                }
            }
            let class = if name == "none" { 0 } else { c.index + 1 };
            classes[range].fill(class.try_into().map_err(|_| Limit::Captures)?);
        }
        drop(captures);
        if Instant::now() >= deadline {
            return Err(Limit::Timeout);
        }
        if cursor.did_exceed_match_limit() {
            return Err(Limit::Captures);
        }
        Ok(Styles::new(self, names, classes, source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn builtins(grammar: Grammar, source: &str) -> Vec<&str> {
        let styles = grammar
            .highlight(source, Instant::now() + Duration::from_secs(3))
            .unwrap();
        styles
            .tokens(1, source)
            .into_iter()
            .filter(|&(_, _, class)| matches!(class, "variable.builtin" | "function.builtin"))
            .map(|(start, end, _)| &source[start - 1..end])
            .collect()
    }

    #[test]
    fn javascript_local_predicates() {
        for grammar in [
            Grammar::Javascript,
            Grammar::Jsx,
            Grammar::Typescript,
            Grammar::Tsx,
        ] {
            for (source, expected) in [
                (
                    "const console = {}; const require = x => x; console.log(require('x'));",
                    vec![],
                ),
                (
                    "function load(require) { return () => require('x'); } function log() { console.log(require('x')); }",
                    vec!["console", "require"],
                ),
                (
                    "console.log(window); { console.log(window); let console, window; } console.log(window);",
                    vec!["console", "window", "console", "window"],
                ),
                (
                    "const {log: console, nested: [require], document = window} = api; console.log(require(document));",
                    vec!["window"],
                ),
                (
                    "const {console: logger, [window.name]: key} = obj; console.log(window);",
                    vec!["window", "console", "window"],
                ),
                (
                    "import console, {load as require} from 'tools'; console.log(require('a'));",
                    vec![],
                ),
                (
                    "import * as window from 'ui'; import {module} from 'm'; window.show(module);",
                    vec![],
                ),
                (
                    "import {console as logger} from 'ui'; console.log(logger);",
                    vec!["console"],
                ),
                (
                    "export {console as require} from 'tools'; export * as document from 'ui'; console.log(require(document));",
                    vec!["console", "require", "document"],
                ),
                (
                    "const console = logger; export {console as require}; require('x');",
                    vec!["require"],
                ),
                (
                    "export default console.log(require('x'));",
                    vec!["console", "require"],
                ),
                (
                    "const o = { [console.name](x = console, console) { return console; } }; use(console);",
                    vec!["console", "console"],
                ),
                (
                    "function f(require) { class X { [require('x')](require) {} } } require('y');",
                    vec!["require"],
                ),
                (
                    "{ console = open(), require = load(); console.log(require('x')); }",
                    vec!["console", "require", "console", "require"],
                ),
                (
                    "{ using /* resource */ console = open(window), require = load(); console.log(require()); } console.log(require());",
                    vec!["window", "console", "require"],
                ),
                (
                    "async function f() { await /* ready */ using console = open(), require = load(); console.log(require()); } console.log(require());",
                    vec!["console", "require"],
                ),
                (
                    "function f() { if (ok) { var module; } return module; } module.exports = f;",
                    vec!["module"],
                ),
                (
                    "function require(x) { return x; } const fn1 = console => console.log(require('x')); console.log(fn1);",
                    vec!["console"],
                ),
                (
                    "try {} catch ({console}) { console.log(1); } for (const document of docs) use(document); use(console, document);",
                    vec!["console", "document"],
                ),
                (
                    "const f = function require() { require(); }; require('x'); this.log(arguments);",
                    vec!["require", "this", "arguments"],
                ),
                (
                    "function f(x = console.log()) { var console; return console; } let console2 = console;",
                    vec!["console", "console"],
                ),
                (
                    "{ let window; use(window); } use(window); const window = create();",
                    vec![],
                ),
                (
                    "class window { *load(...require) { yield require; } } use(window, require);",
                    vec!["require"],
                ),
                (
                    r"{ const \u0063onsole = logger; console.log(1); } console.log(2);",
                    vec!["console"],
                ),
            ] {
                assert_eq!(builtins(grammar, source), expected, "{grammar:?}: {source}");
            }
        }
    }

    #[test]
    fn uncertain_bindings_keep_the_ordinary_capture() {
        assert_eq!(
            builtins(
                Grammar::Javascript,
                "with (obj) { console.log(1); } console.log(2);"
            ),
            ["console"]
        );
        assert!(builtins(Grammar::Javascript, "const [console = ; console.log(1);").is_empty());
    }

    #[test]
    fn parameter_defaults_keep_expression_colors() {
        for grammar in [Grammar::Typescript, Grammar::Tsx] {
            let source = "function f(console: Log, out = console, x = value, y = require, z?: Log) {} type T = [key: number, val?: string];";
            let styles = grammar
                .highlight(source, Instant::now() + Duration::from_secs(3))
                .unwrap();
            let tokens = styles.tokens(1, source);
            let words = |class| {
                tokens
                    .iter()
                    .filter(|&&(_, _, c)| c == class)
                    .map(|&(start, end, _)| &source[start - 1..end])
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                words("variable.parameter"),
                ["console", "out", "x", "y", "z", "key", "val"]
            );
            assert_eq!(words("variable"), ["console", "value"]);
            assert_eq!(words("function.builtin"), ["require"]);
        }
    }

    #[test]
    fn typed_parameters_and_jsx_expressions() {
        for grammar in [Grammar::Typescript, Grammar::Tsx] {
            let source = "function f({console}: Logger, require?: Loader) { console.log(require?.('x')); } console.log(require('x'));";
            assert_eq!(builtins(grammar, source), ["console", "require"]);
        }
        for grammar in [Grammar::Jsx, Grammar::Tsx] {
            let source = "const View = ({document}) => <p>{document.title}</p>; const other = <p>{document.title}</p>;";
            assert_eq!(builtins(grammar, source), ["document"]);
        }
    }

    #[test]
    fn languages_and_positions() {
        let cases = [
            (
                "file.rs",
                "fn f() { let x = 42; }",
                "fn",
                "keyword",
                "42",
                "constant",
            ),
            (
                "file.ts",
                "export function f(a: number) { return 1; }",
                "export",
                "keyword",
                "number",
                "type",
            ),
            (
                "file.tsx",
                "const f = () => <b>x</b>;",
                "const",
                "keyword",
                "b",
                "tag",
            ),
            (
                "file.jsx",
                "function f() { return <b/>; }",
                "return",
                "keyword",
                "b",
                "tag",
            ),
            (
                "file.js",
                "function f() { return 42; }",
                "function",
                "keyword",
                "42",
                "number",
            ),
            (
                "file.py",
                "def f(): return 1",
                "def",
                "keyword",
                "return",
                "keyword",
            ),
            (
                "file.go",
                "package p\nfunc f() int { return 42 }",
                "func",
                "keyword",
                "return",
                "keyword",
            ),
            (
                "x.c",
                "int f() { return 1; }",
                "int",
                "type",
                "return",
                "keyword",
            ),
            (
                "file.cpp",
                "constexpr int f(){ return 42; }",
                "constexpr",
                "keyword",
                "return",
                "keyword",
            ),
            (
                "F.java",
                "public class F { int x = 1; }",
                "class",
                "keyword",
                "int",
                "type",
            ),
            (
                "F.cs",
                "public class F { int f(){ return 1; } }",
                "class",
                "keyword",
                "return",
                "keyword",
            ),
            (
                "f.php",
                "<?php function f(){ return 1; }",
                "function",
                "keyword",
                "return",
                "keyword",
            ),
            ("f.md", "# Title", "#", "punctuation", "Title", "text.title"),
            (
                "f.json",
                r#"{"k":42,"b":true}"#,
                "42",
                "number",
                "true",
                "constant",
            ),
            (
                "Cargo.lock",
                "k = 42 # note",
                "42",
                "number",
                "#",
                "comment",
            ),
            ("f.yaml", "k: 42 # note", "42", "number", "#", "comment"),
            (
                "f.html",
                r#"<b class="test">x</b>"#,
                "b",
                "tag",
                "class",
                "attribute",
            ),
            (
                "f.css",
                "p { color: red; }",
                "p",
                "tag",
                "color",
                "property",
            ),
            (
                "db/schema.sql",
                "SELECT count(*) FROM t -- note",
                "count",
                "function",
                "--",
                "comment",
            ),
            (
                "run",
                "#!/usr/bin/env bash\nif true; then echo yes; fi",
                "if",
                "keyword",
                "then",
                "keyword",
            ),
        ];
        for (path, source, a, ca, b, cb) in cases {
            check_classes(path, source, &[(a, ca), (b, cb)]);
        }
    }

    /// Each word's first occurrence starts inside a token of that class.
    fn check_classes(path: &str, source: &str, words: &[(&str, &str)]) {
        let g = Grammar::detect(path, source.lines().next().unwrap()).unwrap();
        let styles = g
            .highlight(source, Instant::now() + Duration::from_secs(3))
            .unwrap();
        for &(word, class) in words {
            let byte = source.find(word).unwrap();
            let line = source[..byte].matches('\n').count() + 1;
            let col = source[..byte].rsplit('\n').next().unwrap().chars().count() + 1;
            let tokens = styles.tokens(line, source.lines().nth(line - 1).unwrap());
            assert!(
                tokens
                    .iter()
                    .any(|&(s, e, c)| s <= col && col <= e && c.starts_with(class)),
                "{path} {word} {tokens:?}"
            );
        }
    }

    /// The last pair in each row is what a misconfigured query gets wrong.
    // c.hl.header-uses-c-query: a `.h` file is coloured with the grammar
    // navigation reads it with, and a C header exactly as before.
    #[test]
    fn headers_use_the_grammar_navigation_reads() {
        let deadline = || Instant::now() + Duration::from_secs(3);
        let cpp = "namespace a { template<class T> class B {}; }\n";
        let (styles, decided) = Grammar::highlight_header(cpp, deadline(), true).unwrap();
        assert_eq!((styles.grammar(), decided), (Grammar::Cpp, true));
        let classes = styles.tokens(1, cpp.lines().next().unwrap());
        for word in ["namespace", "template", "class"] {
            let start = cpp.find(word).unwrap() + 1;
            assert!(
                classes
                    .iter()
                    .any(|&(s, e, c)| s == start && e == start + word.len() - 1 && c == "keyword"),
                "{word}: {classes:?}"
            );
        }
        let c = "struct point { int x; };\nint area(const struct point *p);\n";
        let (styles, decided) = Grammar::highlight_header(c, deadline(), false).unwrap();
        assert_eq!((styles.grammar(), decided), (Grammar::C, true));
        assert_eq!(
            styles.classes,
            Grammar::C.highlight(c, deadline()).unwrap().classes
        );
    }

    #[test]
    fn a_header_is_decided_at_once_only_where_that_is_quick() {
        let deadline = || Instant::now() + Duration::from_secs(3);
        let read = |source: &str, quick| {
            let (styles, decided) = Grammar::highlight_header(source, deadline(), quick).unwrap();
            (styles.grammar(), decided)
        };
        // C with errors and no sign of C++, and a C++ parse with errors,
        // paint as C until the whole decision runs.
        for source in [
            "struct A { int f() const; };\n",
            "struct A { int f() const; }; // template <class T> in A::f\n",
            "struct A { int f() const; }; const char *s = \"A::f\";\n",
            "struct A { int f() const; int namespaces; };\n",
            "struct A { int f() const; };\n#error needs A::f\n",
            "namespace a { int x = ; }\n",
        ] {
            assert_eq!(read(source, true), (Grammar::C, false), "{source}");
            assert_eq!(read(source, false), (Grammar::Cpp, true), "{source}");
        }
        for source in [
            "struct A { int f() const; };\nint A::f() const { return 0; }\n",
            "template <class T> struct B { T x; };\n",
            "namespace a { int f() const; }\n",
            "using namespace std;\nstruct A { int f() const; };\n",
            "decltype(1) x;\n",
        ] {
            assert_eq!(read(source, true), (Grammar::Cpp, true), "{source}");
        }
        // Clean C that mentions a C++ keyword is C, but only the whole
        // decision can say so.
        for named in ["int namespace_count;\n", "int *p = 0;\n"] {
            assert_eq!(read(named, true), (Grammar::C, false), "{named}");
            assert_eq!(read(named, false), (Grammar::C, true), "{named}");
        }
        assert_eq!(read("int x;\n", true), (Grammar::C, true));
    }

    #[test]
    fn configuration_and_markup_files() {
        type Words = &'static [(&'static str, &'static str)];
        let cases: [(&str, &str, Words); 9] = [
            (
                "Dockerfile.dev",
                "FROM alpine AS build\nRUN echo hi \\\n  # note\n  && true\nENV A=\"b\"\n",
                &[
                    ("FROM", "keyword"),
                    ("\"b\"", "string"),
                    ("# note", "comment"),
                ],
            ),
            (
                "GNUmakefile",
                "# build\nCC := gcc\nifeq ($(OS),x)\n$(error no)\nendif\ninclude config.mk\n",
                &[
                    ("ifeq", "conditional"),
                    ("gcc", "string"),
                    ("# build", "comment"),
                    ("include", "keyword"),
                    ("error", "function"),
                ],
            ),
            (
                "App.csproj",
                "<?xml version=\"1.0\"?>\n<!-- c -->\n<Project Sdk=\"Web\"><![CDATA[ x ]]></Project>\n",
                &[
                    ("xml", "keyword"),
                    ("Web", "string"),
                    ("<!--", "comment"),
                    ("Sdk", "property"),
                ],
            ),
            (
                "site.less",
                "// note\n@import \"a.less\";\n.a { color: @c; }\n",
                &[
                    ("@import", "keyword"),
                    ("\"a.less\"", "string"),
                    ("// note", "comment"),
                    ("color", "property"),
                ],
            ),
            (
                "init.lua",
                "--[[ long\ncomment ]]\nlocal s = [[ text ]]\nreturn s\n",
                &[
                    ("local", "keyword"),
                    ("[[ text", "string"),
                    ("comment ]]", "comment"),
                    ("return", "keyword"),
                ],
            ),
            (
                "main.tf",
                "# c\nresource \"a\" \"b\" {\n  name = \"web-${var.env}\"\n}\n",
                &[
                    ("resource", "keyword"),
                    ("web-", "string"),
                    ("# c", "comment"),
                    ("env", "property"),
                ],
            ),
            (
                "api.proto",
                "// c\nsyntax = \"proto3\";\npackage a.b;\nmessage M {}\n",
                &[
                    ("message", "keyword"),
                    ("\"proto3\"", "string"),
                    ("// c", "comment"),
                    ("a.b", "namespace"),
                ],
            ),
            (
                "schema.gql",
                "# c\ntype User { name: String }\nquery { user(id: \"1\") }\n",
                &[
                    ("type", "keyword"),
                    ("\"1\"", "string"),
                    ("# c", "comment"),
                    ("User", "type"),
                ],
            ),
            (
                ".editorconfig",
                "; c\n[*.md]\nindent_size = 2\n",
                &[
                    ("*.md", "type"),
                    ("indent_size", "property"),
                    ("; c", "comment"),
                ],
            ),
        ];
        for (path, source, words) in cases {
            check_classes(path, source, words);
        }
        use Grammar::*;
        for (path, grammar) in [
            ("Dockerfile", Dockerfile),
            ("Dockerfile.alpine", Dockerfile),
            ("Containerfile.dev", Dockerfile),
            // A known extension keeps its language.
            ("Dockerfile.md", Markdown),
            ("Containerfile.md", Markdown),
            ("Dockerfile.py", Python),
            ("Dockerfile.sh", Shell),
            ("Makefile.toml", Toml),
            ("Containerfile", Dockerfile),
            ("app.dockerfile", Dockerfile),
            ("Makefile", Make),
            ("rules.mk", Make),
            ("pom.xml", Xml),
            ("icon.svg", Xml),
            ("Info.plist", Xml),
            ("Directory.Build.props", Xml),
            ("vars.tfvars", Hcl),
            ("terragrunt.hcl", Hcl),
            ("setup.cfg", Ini),
        ] {
            assert_eq!(Grammar::detect(path, ""), Some(grammar), "{path}");
        }
        assert!(Grammar::detect("Dockerfile.py", "").unwrap().navigable());
    }

    #[test]
    fn scalar_columns_across_crlf_and_limits() {
        let g = Grammar::Rust;
        let deadline = Instant::now() + Duration::from_secs(1);
        let s = "/* 🥝\r\n🍐e\u{301} */ fn x() {}";
        let h = g.highlight(s, deadline).unwrap();
        let tokens = h.tokens(2, s.lines().nth(1).unwrap());
        assert_eq!(tokens[0], (1, 6, "comment"));
        assert_eq!(tokens[1], (8, 9, "keyword"));
        assert!(matches!(
            g.highlight(s, Instant::now()),
            Err(Limit::Timeout)
        ));
        for long in ["x".repeat(16385), "x\n".repeat(524289)] {
            assert!(matches!(g.highlight(&long, deadline), Err(Limit::Size)));
        }
        assert_eq!(
            Grammar::detect("run", "#!/usr/bin/env -S python3.11 -u"),
            Some(Grammar::Python)
        );
        assert_eq!(Grammar::detect("run", "plain"), None);
    }
}
