use rvw_git::{Budgets, DirectoryStore, Reader};
use rvw_intelligence::{
    Grammar,
    navigation::{Answer, Badge, Index},
};
use rvw_server::navigation::{Blobs, Stats};
use std::{
    fs,
    sync::{Arc, RwLock},
};

// No parse time limit: a busy machine must not change the answers.
fn blobs() -> Blobs {
    Blobs::without_time_limit()
}

fn build(files: &[(&str, &[u8])], budgets: Budgets) -> (Index, Stats) {
    build_with(&mut blobs(), files, budgets)
}

fn build_with(blobs: &mut Blobs, files: &[(&str, &[u8])], budgets: Budgets) -> (Index, Stats) {
    let root = tempfile::tempdir().unwrap();
    let objects = tempfile::tempdir().unwrap();
    for (path, bytes) in files {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    let reader = Reader::new(
        root.path(),
        Arc::new(DirectoryStore::new(objects.path()).unwrap()),
    )
    .unwrap()
    .with_budgets(budgets);
    let shot = reader.snapshot("WORKTREE").unwrap();
    let index = RwLock::new(Index::default());
    let stats = blobs
        .build(&reader, &shot, &Default::default(), &index, || false)
        .unwrap();
    (index.into_inner().unwrap(), stats)
}

// In Shift-JIS, GBK and Big5 the second byte of a character can be a
// backslash or a brace, which changes how the parser reads later lines.
#[test]
fn a_file_the_parser_may_misread_counts_as_unread() {
    let user = "using Lib;\nnamespace App { class U { void M() { Panel p; } } }";
    let other = b"namespace Lib { public class Panel {} }";
    let answers = |text: &[u8]| {
        let a = [
            b"namespace App {\nclass T { ".as_slice(),
            text,
            b" }\nclass Panel {}\n}",
        ]
        .concat();
        let files = [("A.cs", &*a), ("B.cs", other), ("U.cs", user.as_bytes())];
        let (index, stats) = build(&files, Budgets::default());
        assert_eq!(stats.skipped, 0);
        let at = user.lines().nth(1).unwrap().find("Panel").unwrap() as u32 + 1;
        let jumps = match index.lookup("U.cs", 2, at) {
            Answer::Jump { target, .. } => Some(target.path == "A.cs"),
            _ => None,
        };
        (jumps, index.unsure_at("U.cs", 2, at))
    };
    for text in [
        // The last one lines up as a UTF-8 character before the backslash.
        b"string s = \"\x95\\\";".as_slice(),
        b"string s = $\"\x83\x7b\";",
        b"string s = \"\xb1\xc3\xa9\\\";",
        // Big5 letters of a name, in code.
        b"int \xa4\xa4\xa4\xe5 = 1;",
    ] {
        assert_eq!(answers(text), (None, true), "{text:?}");
    }
    // Latin-1 marks only its own line.
    for text in [
        b"string s = \"caf\xe9\";".as_slice(),
        b"/* d\xe9j\xe0 vu, \xe9t\xe9. */",
        // An error elsewhere in the file changes nothing.
        b"int a = ; /* \xe9t\xe9 */",
        b"\n#region \xe9t\xe9\n#endregion\n",
    ] {
        assert_eq!(answers(text), (Some(true), false), "{text:?}");
    }
}

// A no-break or ideographic space is no parse error in JavaScript. Replaced,
// it joins `var` and the name after it.
#[test]
fn a_replaced_character_in_code_counts_as_unread() {
    let answer = |path: &str, text: &[u8], line: u32, column: u32| {
        let (index, stats) = build(&[(path, text)], Budgets::default());
        assert_eq!(stats.skipped, 0);
        let jump = matches!(index.lookup(path, line, column), Answer::Jump { .. });
        (jump, index.unsure_at(path, line, column))
    };
    for (path, keyword) in [("a.js", "var"), ("a.ts", "let")] {
        // The last one lines up as a valid no-break space in GBK.
        for space in [b"\xa0".as_slice(), b"\xa1\xa1", b"\xc2\xa0"] {
            let text = [
                b"function size() {}\nfunction m() {\n  ".as_slice(),
                keyword.as_bytes(),
                space,
                b"first = 1,\n      size = 2;\n  return size;\n}\n// \xe9",
            ]
            .concat();
            assert!(answer(path, &text, 5, 10).1, "{path} {space:?}");
        }
        // Marks only the names on its own line where it is text.
        let text = b"function size() {}\nf(\"\xe9t\xe9\", `\xe9 ${1}`, /\xe9/); // \xe9\nsize();";
        assert_eq!(answer(path, text, 3, 1), (true, false), "{path}");
        // Inside an interpolation it is code again.
        let text = b"function size() {}\nf(`${\xe9}`);\nsize();";
        assert!(answer(path, text, 3, 1).1, "{path}");
    }
    // It leaves this comment open, and no node covers it.
    let text = b"fn run() {}\nfn go() { run(); }\n/* a *\xe9/\n";
    assert!(answer("lib.rs", text, 2, 11).1);
}

// A replaced include path names no file, so one of two headers goes missing.
#[test]
fn a_replaced_import_path_counts_as_unread() {
    let answer = |text: &[u8]| {
        let header = b"void run(void);";
        let files = [("a.h", &header[..]), ("\u{e9}.h", header), ("use.c", text)];
        let (index, _) = build(&files, Budgets::default());
        let jump = matches!(index.lookup("use.c", 3, 18), Answer::Jump { .. });
        (jump, index.unsure_at("use.c", 3, 18))
    };
    let code = "#include \"a.h\"\n#include \"\u{e9}.h\"\nvoid use(void) { run(); }";
    assert_eq!(answer(code.as_bytes()), (false, false));
    let latin: Vec<u8> = code.chars().map(|c| c as u32 as u8).collect();
    assert_eq!(answer(&latin), (false, true));
}

// The same for a module that is forwarded and a Rust file that is included.
// With `export *` another module can take its place, and `require` falls back
// to the local line.
#[test]
fn a_replaced_forwarding_path_counts_as_unread() {
    let unsure = |files: &[(&str, &[u8])], user: &str| {
        let (index, _) = build(files, Budgets::default());
        index.unsure_at(user, 2, 1)
    };
    let run = b"export function run() {}".as_slice();
    for (name, replaced) in [("\u{e9}".as_bytes(), false), (b"\xe9", true)] {
        let hop = [b"export * from \"./", name, b"\";"].concat();
        let files = [
            ("use.ts", &b"import { run } from \"./index\";\nrun();"[..]),
            ("index.ts", b"export * from \"./hop\";"),
            ("hop.ts", &hop),
            ("hop/index.ts", b"export * from \"../b\";"),
            ("b.ts", run),
            ("\u{e9}.ts", run),
        ];
        assert_eq!(unsure(&files, "use.ts"), replaced);
        let hop = [b"module.exports = require(\"./", name, b"\");"].concat();
        let files = [
            (
                "use.js",
                &b"const { run } = require(\"./index\");\nrun();"[..],
            ),
            ("index.js", b"module.exports = require(\"./hop\");"),
            ("hop.js", &hop),
            ("\u{e9}.js", b"module.exports = { run() {} };"),
        ];
        assert_eq!(unsure(&files, "use.js"), replaced);
        let lib = [
            b"fn go() {\nrun(); }\ninclude!(\"",
            name,
            b".rs\");\nfn run() {}",
        ]
        .concat();
        assert_eq!(unsure(&[("src/lib.rs", &lib)], "src/lib.rs"), replaced);
    }
}

// After an open string the parser drops `\\t` and indexes `Total`, which no
// split of the bytes gives. So it does with `\\A` in a name.
#[test]
fn a_name_only_the_index_holds_is_marked() {
    let other = b"package app;\nclass Total {}\nclass Run {}";
    let string = b"class M { String[] h = {\"\x94\x5c\", \"\\tTotal\"}; }".as_slice();
    for (text, word) in [(string, "Total"), (b"class M { \x94\x5cARun a; }", "Run")] {
        let text = [b"package app;\n", text].concat();
        let files = [("app/M.java", &text[..]), ("app/Other.java", other)];
        let (index, _) = build(&files, Budgets::default());
        let shown = String::from_utf8_lossy(&text);
        let line = shown.lines().nth(1).unwrap();
        let at = line[..line.find(word).unwrap()].chars().count() as u32 + 1;
        let mut links = index.links("app/M.java");
        let link = links.find(|l| l.span.line == 2 && l.span.columns[0] == at);
        assert!(link.is_some_and(|l| l.incomplete), "{word}");
        assert!(index.unsure_at("app/M.java", 2, at), "{word}");
    }
}

// The original spelling of a replaced name is lost, so any name beyond ASCII
// may be declared there.
#[test]
fn a_replaced_name_can_be_any_name_beyond_ascii() {
    let class =
        |namespace: &str| format!("namespace {namespace} {{ public class Gr\u{f6}\u{df}e {{}} }}");
    let latin: Vec<u8> = class("App").chars().map(|c| c as u32 as u8).collect();
    let (other, user) = (
        class("Lib"),
        "using Lib;\nnamespace App { class U { Gr\u{f6}\u{df}e g; } }",
    );
    let (index, _) = build(
        &[
            ("A.cs", &latin),
            ("B.cs", other.as_bytes()),
            ("U.cs", user.as_bytes()),
        ],
        Budgets::default(),
    );
    let at = "namespace App { class U { ".len() as u32 + 1;
    let answer = index.lookup("U.cs", 2, at);
    assert!(!matches!(answer, Answer::Jump { .. }), "{answer:?}");
    assert!(index.unsure_at("U.cs", 2, at));
}

#[test]
fn global_partial_type_overloads_span_directories() {
    let panel = "partial class Panel {
    void Paint(double x) {}
    void Run() { this.Paint(3); Paint(3); }
}";
    let (index, stats) = build(
        &[
            ("Panel.cs", panel.as_bytes()),
            (
                "Types/Extra.cs",
                b"partial class Panel { void Paint(int x) {} }",
            ),
            (
                "Other.cs",
                b"namespace Other; partial class Panel { void Paint(long x) {} }",
            ),
        ],
        Budgets::default(),
    );
    assert_eq!(stats.skipped, 0);
    assert!(!index.incomplete);
    for (offset, _) in panel.lines().nth(2).unwrap().match_indices("Paint") {
        let answer = index.lookup("Panel.cs", 3, offset as u32 + 1);
        let Answer::Matches { targets, .. } = answer else {
            panic!("expected both overloads, got {answer:?}");
        };
        assert_eq!(
            targets.iter().map(|t| t.path).collect::<Vec<_>>(),
            ["Panel.cs", "Types/Extra.cs"]
        );
    }
}

const RUN: &str = "namespace N; partial class Widget { void Run(){ this.Print(3); } }";
const WIDGET: &[u8] = b"namespace N; partial class Widget { void Print(double x) {} }";
const MORE: &str = "namespace N; partial class Widget { void Print(int x) {} }";

fn print_call(index: &Index) -> Answer<'_> {
    index.lookup("Run.cs", 1, RUN.find("Print").unwrap() as u32 + 1)
}

#[test]
fn unreadable_source_keeps_a_single_visible_overload_in_a_list() {
    let utf16: Vec<_> = format!("\u{feff}{MORE}")
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    for bytes in [
        utf16,
        format!("{MORE}\0").into_bytes(),
        format!("{MORE:256}").into_bytes(),
    ] {
        let (index, stats) = build(
            &[
                ("Run.cs", RUN.as_bytes()),
                ("Widget.cs", WIDGET),
                ("More.cs", &bytes),
            ],
            Budgets {
                diff_bytes: 192,
                ..Default::default()
            },
        );
        assert_eq!(stats.skipped, 1);
        // The skipped file can spell `Print`, so the answer is a list.
        assert!(!index.incomplete);
        let answer = print_call(&index);
        assert!(
            matches!(answer, Answer::Matches { badge: Badge::BestMatches, ref targets, .. }
            if targets.len() == 1 && targets[0].path == "Widget.cs"),
            "{answer:?}"
        );
    }
}

#[test]
fn unreadable_assets_leave_a_unique_definition_resolved() {
    let (index, stats) = build(
        &[
            ("Run.cs", RUN.as_bytes()),
            ("Types/Widget.cs", WIDGET),
            (
                "Other.cs",
                b"namespace Other; class Widget { void Print(int x) {} }",
            ),
            ("binary.bin", b"\0"),
            ("info.md", b"\xff"),
            ("large.dat", &[0; 256]),
        ],
        Budgets {
            diff_bytes: 128,
            ..Default::default()
        },
    );
    assert_eq!(stats.skipped, 0);
    assert!(!index.incomplete);
    let answer = print_call(&index);
    assert!(
        matches!(answer, Answer::Jump { badge: Badge::Resolved, ref target }
        if target.path == "Types/Widget.cs"),
        "{answer:?}"
    );
}

#[test]
fn a_readable_first_line_can_identify_unreadable_source() {
    let (index, stats) = build(
        &[
            ("script", b"#!/usr/bin/env python3\n# \xff"),
            ("page", b"<?php\n\0"),
        ],
        Budgets::default(),
    );
    assert_eq!(stats.skipped, 1);
    assert!(!index.incomplete);
}

#[test]
fn bytes_that_are_not_utf8_are_replaced() {
    // Latin-1 in a comment, as in Spring's OpMultiply.java.
    let more = [MORE.as_bytes(), b"\n// \xe9t\xe9 Paint\n"].concat();
    let (index, stats) = build(
        &[
            ("Run.cs", RUN.as_bytes()),
            ("Widget.cs", WIDGET),
            ("More.cs", &more),
            ("Paint.cs", b"namespace N; class Paint {}"),
            ("Use.cs", b"namespace N; class Use { Paint p; Widget w; }"),
        ],
        Budgets::default(),
    );
    assert_eq!(stats.skipped, 0);
    let answer = print_call(&index);
    assert!(
        matches!(answer, Answer::Matches { ref targets, .. } if targets.len() == 2),
        "{answer:?}"
    );
    // A name on a line with replaced bytes may have been spelled with them.
    let lookup = |name| {
        index.unsure_at(
            "Use.cs",
            1,
            b"namespace N; class Use { Paint p; Widget w; }"
                .windows(6)
                .position(|w| w == name)
                .unwrap() as u32
                + 1,
        )
    };
    assert!(lookup(b"Paint "));
    assert!(!lookup(b"Widget"));
}

#[test]
fn header_init_captures_shadow_only_inside_the_lambda() {
    for capture in [
        "&value(other)",
        "&value = other",
        "value(other)",
        "value = other",
        "value{other}",
    ] {
        let header = format!(
            "#pragma once
inline int run(int value,
               int other) {{
    auto f{{[{capture}] {{
        return value;
    }}}};
    return f() + value;
}}"
        );
        let mut files = vec![("run.h", header.as_bytes())];
        for paired in [false, true] {
            if paired {
                files.push((
                    "main.cpp",
                    b"#include \"run.h\"\nint main() { return run(4, 20); }",
                ));
            }
            let (index, stats) = build(&files, Budgets::default());
            assert_eq!(stats.skipped, 0);
            assert!(!index.incomplete);
            for (line, name, expected) in [(5, "value", 4), (4, "other", 3), (7, "value", 2)] {
                assert_scoped(&index, &header, line, name, expected);
            }
        }
    }
}

fn assert_scoped(index: &Index, header: &str, line: usize, name: &str, expected: u32) {
    let column = header.lines().nth(line - 1).unwrap().rfind(name).unwrap() + 1;
    let answer = index.lookup("run.h", line as u32, column as u32);
    let Answer::Jump {
        target,
        badge: Badge::Scoped,
        ..
    } = &answer
    else {
        panic!("{header} at {line}:{column} got {answer:?}");
    };
    assert_eq!(
        (target.path, target.span.line),
        ("run.h", expected),
        "{header} at {line}:{column} got {answer:?}"
    );
}

#[test]
fn requires_parameters_end_with_the_requirement_body() {
    let source = "template<class T>
bool test(long value) {
    constexpr bool ok = requires(decltype(value) first,
                                 T value,
                                 decltype(value) last) {
        sizeof(value);
        requires (sizeof(value) == sizeof(int));
    };
    return ok && value > 0;
}";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for (line, expected) in [(3, 2), (5, 4), (6, 4), (7, 4), (9, 2)] {
        assert_scoped(&index, source, line, "value", expected);
    }
}

#[test]
fn nested_requires_parameters_shadow_only_their_own_requirements() {
    let source = "long value;
template<class T>
requires requires(T value) {
    requires requires(short value) {
        sizeof(value);
    };
    sizeof(value);
}
int read() { return value; }";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for (line, expected) in [(5, 4), (7, 3), (9, 1)] {
        assert_scoped(&index, source, line, "value", expected);
    }
}

#[test]
fn header_nested_captures_use_the_enclosing_binding_in_each_initializer() {
    let header = "struct Runner {
    int run(int value) {
        auto outer = [value = value + 1]() {
            auto inner = [&value(value)] {
                return value;
            };
            return inner() + value;
        };
        return outer() + value;
    }
};";
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    for (line, expected) in [(3, 2), (4, 3), (5, 4), (7, 3), (9, 2)] {
        assert_scoped(&index, header, line, "value", expected);
    }
}

#[test]
fn c_header_designators_and_quoted_lambdas_preserve_c_bindings() {
    let header = r#"/* namespace example { template <class T> } */
static const char text[] = "[&value(other)] { return value; }";
static inline int run(int class, int (*apply)(int)) {
    int items[3] = { [1] = (int){class} };
    return apply(items[1]) + class;
}"#;
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    assert_eq!(index.symbols("run.h").unwrap().grammar(), Grammar::C);
    for (line, name, expected) in [
        (4, "class", 3),
        (5, "apply", 3),
        (5, "items", 4),
        (5, "class", 3),
    ] {
        assert_scoped(&index, header, line, name, expected);
    }
}

#[test]
fn header_grammar_is_independent_of_cached_source_suffixes() {
    let mut blobs = blobs();
    let lambda = b"inline int f(int x) { return [x = x + 1] { return x; }(); }";
    let array = b"int items[3] = { [1] = 2 };";
    let (sources, _) = build_with(
        &mut blobs,
        &[("a.c", lambda), ("b.cpp", array)],
        Budgets::default(),
    );
    let headers: &[(&str, &[u8])] = &[("a.h", lambda), ("b.h", array)];
    let (first, _) = build_with(&mut blobs, headers, Budgets::default());
    let (second, _) = build_with(&mut blobs, headers, Budgets::default());
    for (path, grammar) in [("a.h", Grammar::Cpp), ("b.h", Grammar::C)] {
        let facts = first.symbols(path).unwrap();
        assert_eq!(facts.grammar(), grammar);
        assert!(std::ptr::eq(facts, second.symbols(path).unwrap()));
    }
    assert_eq!(sources.symbols("a.c").unwrap().grammar(), Grammar::C);
    assert_eq!(sources.symbols("b.cpp").unwrap().grammar(), Grammar::Cpp);
}

#[test]
fn damaged_header_capture_keeps_both_possible_bindings() {
    let header = "int run(int value) {
    auto f = [value{value +}] {
        return value;
    };
    return value;
}";
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    let answer = index.lookup("run.h", 3, 16);
    let Answer::Matches {
        badge: Badge::BestMatches,
        targets,
        ..
    } = answer
    else {
        panic!("expected both bindings, got {answer:?}");
    };
    assert_eq!(
        targets.iter().map(|t| t.span.line).collect::<Vec<_>>(),
        [2, 1]
    );
    assert_scoped(&index, header, 5, "value", 1);
}

#[test]
fn header_range_loop_shadows_the_parameter_only_in_the_body() {
    for prefix in [
        "using namespace std;",
        "namespace s = std;",
        "// namespace example",
        "",
    ] {
        let header = format!(
            "#include <cstddef>\n{prefix}\ninline int run(int value) {{
    int sum = 0;
    int xs[] = {{7}};
    for (int value : xs) {{
        sum += value;
    }}
    return sum + value;
}}"
        );
        let mut files = vec![("run.h", header.as_bytes())];
        for paired in [false, true] {
            if paired {
                files.push((
                    "main.cpp",
                    b"#include \"run.h\"\nint main() { return run(4) != 11; }",
                ));
            }
            let (index, stats) = build(&files, Budgets::default());
            assert_eq!(stats.skipped, 0);
            assert_scoped(&index, &header, 7, "value", 6);
            assert_scoped(&index, &header, 9, "value", 3);
        }
    }
}

#[test]
fn header_range_without_brackets_limits_both_loop_names() {
    let header = "#include <initializer_list>\nclass Runner { public:
    int run(int value, int offset) {
        int sum = 0;
        for (int offset = 1; int value : {value, offset}) {
            sum += value + offset;
        }
        return sum + value + offset;
    }
};";
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    for (line, name, expected) in [
        (5, "value", 3),
        (5, "offset", 5),
        (6, "value", 5),
        (6, "offset", 5),
        (8, "value", 3),
        (8, "offset", 3),
    ] {
        assert_scoped(&index, header, line, name, expected);
    }
}

#[test]
fn c_header_keywords_and_macros_keep_c_bindings() {
    let header = r#"#define IGNORE(tokens)
IGNORE(using namespace std;)
static inline int run(int namespace, int template) {
    int class = namespace;
    int items[2] = { [1] = template };
    return class + items[1];
}"#;
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    assert_eq!(index.symbols("run.h").unwrap().grammar(), Grammar::C);
    for (line, name, expected) in [
        (4, "namespace", 3),
        (5, "template", 3),
        (6, "class", 4),
        (6, "items", 5),
    ] {
        assert_scoped(&index, header, line, name, expected);
    }
}

#[test]
fn c_typedef_named_namespace_is_not_an_alias_declaration() {
    let header = "typedef int namespace;
enum { price = 2 };
namespace cost = price;
static inline int run(int class) {
    return cost + class;
}";
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    assert_eq!(index.symbols("run.h").unwrap().grammar(), Grammar::C);
    assert_scoped(&index, header, 5, "class", 4);
}

#[test]
fn header_condition_declaration_shadows_only_in_the_if() {
    let header = "inline int run(int value) {
    if (int value = 7) {
        return value;
    }
    return value;
}";
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    assert_scoped(&index, header, 3, "value", 2);
    assert_scoped(&index, header, 5, "value", 1);
}

#[test]
fn header_range_survives_unparsed_macro_elsewhere() {
    let header = "#define DECLARE(name) int name;
DECLARE(counter)
inline int run(int value) {
    int xs[] = {7};
    for (int value : xs)
        return value;
    return value;
}";
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    assert_scoped(&index, header, 6, "value", 5);
    assert_scoped(&index, header, 7, "value", 3);
}

#[test]
fn header_condition_bindings_survive_unrelated_parse_errors() {
    for statement in [
        "if (int value = 7)",
        "while (int value{7})",
        "if (int value = {7})",
        "if (int (value) = 7)",
        "for (; int value = {7}; )",
        "switch (const int value = 7)",
        "if (int value = 7; value > 0)",
        "switch (int value{7}; value)",
        "if (auto seed = 7; int value = seed)",
        "for (; int value = 7; )",
    ] {
        let label = if statement.starts_with("switch") {
            "default: "
        } else {
            ""
        };
        let header = format!(
            "#define DECLARE(name) int name;
DECLARE(counter)
inline int run(int value) {{
    int result = value;
    {statement} {{
        {label}return value;
    }}
    return result + value;
}}"
        );
        let mut files = vec![("run.h", header.as_bytes())];
        for paired in [false, true] {
            if paired {
                files.push((
                    "main.cpp",
                    b"#include \"run.h\"\nint main() { return run(4) != 7; }",
                ));
            }
            let (index, stats) = build(&files, Budgets::default());
            assert_eq!(stats.skipped, 0);
            for (line, expected) in [(4, 3), (6, 5), (8, 3)] {
                assert_scoped(&index, &header, line, "value", expected);
            }
        }
    }
}

#[test]
fn for_condition_shadows_after_initializer_through_update() {
    let header = "inline int run(int value) {
    for (int seed = value;
         int value = seed;
         ++value) {
        return value;
    }
    return value;
}";
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    for (line, expected) in [(2, 1), (4, 3), (5, 3), (7, 1)] {
        assert_scoped(&index, header, line, "value", expected);
    }
    assert_scoped(&index, header, 3, "seed", 2);
}

#[test]
fn for_condition_declarations_can_parse_cleanly_as_arithmetic() {
    for (declaration, access, conversion) in [
        ("Node *node = next", "->", ""),
        (
            "Node &node = *next",
            ".",
            "explicit operator bool() const { return cost != 0; }",
        ),
    ] {
        let source = format!(
            "struct Node {{ int cost; Node *next; {conversion} }};
inline int run(Node *node, Node *next) {{
    int total = 0;
    for (; {declaration}; next = node{access}next) {{
        total += node{access}cost;
    }}
    return total + node->cost;
}}"
        );
        for path in ["run.h", "run.hpp", "run.cpp"] {
            let (index, stats) = build(&[(path, source.as_bytes())], Budgets::default());
            assert_eq!(stats.skipped, 0);
            for (line, expected) in [(4, 4), (5, 4), (7, 2)] {
                let column = source.lines().nth(line - 1).unwrap().rfind("node").unwrap() + 1;
                let answer = index.lookup(path, line as u32, column as u32);
                assert!(
                    matches!(&answer, Answer::Jump { target, badge: Badge::Scoped, .. }
                        if target.path == path && target.span.line == expected),
                    "{path} {source} at {line}:{column} got {answer:?}"
                );
            }
        }
    }
}

#[test]
fn for_condition_assignment_preserves_the_enclosing_name() {
    let header = "static inline int run(int value, int next) {
    for (; value = next; value = 0) {
        return value;
    }
    return value;
}";
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    assert_eq!(index.symbols("run.h").unwrap().grammar(), Grammar::C);
    for line in [2, 3, 5] {
        assert_scoped(&index, header, line, "value", 1);
    }
}

#[test]
fn header_pointer_condition_can_look_like_c_multiplication() {
    let header = "inline int run(int value, int *ptr) {
    if (int *value = ptr)
        return *value;
    return value;
}";
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    assert_scoped(&index, header, 3, "value", 2);
    assert_scoped(&index, header, 4, "value", 1);
}

#[test]
fn c_header_assignments_do_not_introduce_condition_bindings() {
    let header = "#define DECLARE(name) int name;
DECLARE(counter)
#define bool(x) (x)
static inline int run(int value) {
    const int class = 7;
    int items[2] = { [1] = class };
    if (bool(value) = items[1])
        return value;
    for (; value = class; )
        return value;
    return value;
}";
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    assert_eq!(index.symbols("run.h").unwrap().grammar(), Grammar::C);
    for line in [8, 10, 11] {
        assert_scoped(&index, header, line, "value", 4);
    }
    assert_scoped(&index, header, 9, "class", 5);
}

#[test]
fn header_initializer_reaches_condition_and_else_inside_linkage_guard() {
    let header = r#"#ifdef __cplusplus
extern "C" {
#endif
inline int run(int value) {
    if (int value = 7;
        value < 0)
        return 0;
    else
        return value;
}
#ifdef __cplusplus
}
#endif"#;
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    for line in [6, 9] {
        assert_scoped(&index, header, line, "value", 5);
    }
}

#[test]
fn commented_reference_in_for_condition() {
    check_condition_name("int & /* current slot */ value = items[i]", "");
}

#[test]
fn grouped_condition_declarators() {
    for (declaration, access) in [
        ("int (*value) = items", "*"),
        ("bool (*value) = &flag", "*"),
        ("Number /* type */ (( /* before */ *value)) = items", "*"),
        ("auto *(& /* ref */ value) = ptr", "*"),
        ("int *( /* name */ value) {items}", "*"),
        ("Number *(value) = items", "*"),
        ("Ptr (&value) = ptr", "*"),
        ("Number *(value) /* slot */ {items}", "*"),
        ("Number (&value) = items[i]", ""),
        ("int ((value)) = items[i]", ""),
    ] {
        check_condition_name(declaration, access);
    }
}

fn check_condition_name(declaration: &str, access: &str) {
    for statement in [
        format!("for (int i = value; {declaration}; total += {access}value)"),
        format!("if ({declaration})"),
        format!("while ({declaration})"),
        format!("switch ({declaration})"),
    ] {
        let switch = statement.starts_with("switch");
        if switch && !access.is_empty() {
            continue;
        }
        let label = if switch { "case 7: " } else { "" };
        let source = format!(
            "typedef int Number, *Ptr;
int run(int value) {{
    bool flag = true; int items[] = {{7,0}}, *ptr = items, i = 0, total = 0;
    {statement} {{
        {label}total += {access}value;
    }}
    return total + value;
}}"
        );
        for path in ["run.h", "run.hpp", "run.cpp"] {
            let (index, stats) = build(&[(path, source.as_bytes())], Budgets::default());
            assert_eq!(stats.skipped, 0);
            let mut uses = vec![(5, 4), (7, 2)];
            if statement.starts_with("for") {
                uses.push((4, 4));
            }
            for (line, expected) in uses {
                let column = source
                    .lines()
                    .nth(line - 1)
                    .unwrap()
                    .rfind("value")
                    .unwrap()
                    + 1;
                let answer = index.lookup(path, line as u32, column as u32);
                assert!(
                    matches!(&answer, Answer::Jump { target, badge: Badge::Scoped, .. }
                    if target.path == path && target.span.line == expected),
                    "{path} {source} at {line}:{column} got {answer:?}"
                );
            }
        }
    }
}

#[test]
fn grouped_call_arguments_are_not_declarators() {
    for prefix in [
        "#define Number(x) (x)",
        "#define Number(x) (x)\ntypedef int Number;",
        "typedef int Number;\n#define Number(x) (x)",
        "int& Number(int& x) { return x; }",
    ] {
        let source = format!(
            "{prefix}
int run(int *value) {{
    for (; Number( /* slot */ (*value)) = 7; ++*value) {{
        return *value;
    }}
    return *value;
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        let parameter = prefix.lines().count() + 1;
        for offset in [1, 2, 4] {
            assert_scoped(
                &index,
                &source,
                parameter + offset,
                "value",
                parameter as u32,
            );
        }
    }
}

#[test]
fn callable_parameter_shadows_the_type_only_in_its_function() {
    let header = "typedef int Number;
int assign(int *value, int& (*Number)(int&)) {
    if (Number(*value) = 7)
        return *value;
    return 0;
}
int read(int value, int *ptr) {
    if (Number (*value) = ptr)
        return *value;
    return value;
}";
    let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
    assert_scoped(&index, header, 4, "value", 2);
    assert_scoped(&index, header, 9, "value", 8);
    assert_scoped(&index, header, 10, "value", 7);
}

#[test]
fn callable_shadow_ends_before_the_next_condition() {
    for (start, end) in [
        ("if (auto Number = read; ", ") {}"),
        ("for (auto Number = read; ", "; ) { break; }"),
        ("switch (auto Number = read; ", ") { default: break; }"),
        ("[&](auto Number) { if (", ") {} }(read);"),
        ("[&](auto Number = read) { if (", ") {} }(read);"),
        ("[&, Number = read] { if (", ") {} }();"),
        ("while (auto Number = read) { if (", ") {} break; }"),
        ("{ auto (Number) = read; if (", ") {} }"),
        ("for (auto Number : functions) { if (", ") {} }"),
        (
            "try { throw read; } catch (int &(*Number)(int&)) { if (",
            ") {} }",
        ),
        ("{ auto &[Number] = functions; if (", ") {} }"),
    ] {
        let source = format!(
            "using Number = int;
int& read(int& x) {{ return x; }}
int run(int *value) {{
    int &(*functions[])(int&) = {{read}}; int next = 9;
    {start}Number(*value) = 7{end}
    if (Number (*value) = &next)
        return *value;
    return *value;
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        assert_scoped(&index, &source, 5, "value", 3);
        assert_scoped(&index, &source, 7, "value", 6);
        assert_scoped(&index, &source, 8, "value", 3);
    }
}

#[test]
fn callable_prototype_parameter_does_not_hide_a_later_type() {
    let source = "using Number = int;
int run(int value, int *ptr) {
    void invoke(int &(*Number)(int&));
    if (Number (*value) = ptr)
        return *value;
    return value;
}";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    assert_scoped(&index, source, 5, "value", 4);
    assert_scoped(&index, source, 6, "value", 2);
}

#[test]
fn condition_lookup_sees_the_complete_class() {
    for (before, after) in [
        ("int& Number(int&);", ""),
        ("", "int& Number(int& v) { return v; }"),
        ("", "int& (*Number)(int&);"),
        ("Fn Number;", ""),
        ("", "template<class T> int& Number(T& v) { return v; }"),
    ] {
        for (start, end) in [("if (", ")"), ("for (; ", "; )")] {
            let source = format!(
                "using Number = int;
struct Fn {{ int& operator()(int&); }};
struct Reader {{
    {before}
    int run(int *value) {{
        {start}Number(*value) = 7{end}
            return *value;
        return *value;
    }}
    {after}
}};"
            );
            let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
            for line in [6, 7, 8] {
                assert_scoped(&index, &source, line, "value", 5);
            }
        }
    }
}

#[test]
fn imported_callable_expires_with_its_block() {
    let source = "using Number = int;
namespace lib { int& Number(int& v) { return v; } }
int run(int *value, int *next) {
    {
        using lib::Number;
        for (; Number(*value) = 7; )
            return *value;
    }
    if (Number (*value) = next)
        return *value;
    return *value;
}";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for (line, expected) in [(6, 3), (7, 3), (10, 9), (11, 3)] {
        assert_scoped(&index, source, line, "value", expected);
    }
}

#[test]
fn qualified_condition_lookup_distinguishes_types_from_values() {
    for (outer, member, rhs, expected) in [
        ("int& Number(int&);", "using Number = int;", "next", 5),
        ("using Number = int;", "static int& Number(int&);", "7", 4),
    ] {
        for (owner, method, local) in [
            (
                "struct Reader : Base { int run(int*, int*); };",
                "Reader::run",
                "",
            ),
            (
                "struct Reader : Base { using Base::Number; int run(int*, int*); };",
                "Reader::run",
                "",
            ),
            (
                "struct Reader : Base { struct Inner { int run(int*, int*); }; };",
                "Reader::Inner::run",
                "",
            ),
            ("", "run", "using lib::Number;"),
        ] {
            let source = format!(
                "{outer}
struct Base {{ {member} }}; namespace lib {{ {member} }}
{owner}
int {method}(int *value, int *next) {{ {local}
    while (Number(*value) = {rhs})
        return *value;
    return *value;
}}"
            );
            let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
            assert_scoped(&index, &source, 6, "value", expected);
            assert_scoped(&index, &source, 7, "value", 4);
        }
    }
}

#[test]
fn unresolved_condition_keeps_both_candidates_through_loop_update() {
    for (base, local) in [(": External", ""), ("", "using external::Number;")] {
        let source = format!(
            "using Number = int;
struct Reader {base} {{
    int run(int *value) {{ {local}
        for (; Number(*value) = source();
             ++*value)
            return *value;
        return *value;
    }}
}};"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for line in [4, 5, 6] {
            let column = source.lines().nth(line - 1).unwrap().find("value").unwrap() + 1;
            let answer = index.lookup("run.h", line as u32, column as u32);
            assert!(
                matches!(&answer, Answer::Matches { badge: Badge::BestMatches, targets, .. }
                if targets.len() == 2 && [3, 4].iter().all(|line| targets.iter().any(|t| t.span.line == *line))),
                "{source} at {line} got {answer:?}"
            );
        }
        assert_scoped(&index, &source, 7, "value", 3);
    }
}

#[test]
fn later_macro_does_not_hide_an_earlier_alias() {
    let source = "using Number = int;
int run(int *value, int *next) {
    if (Number (*value) = next)
        return *value;
    return *value;
}
#define Number(x) (x)";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    assert_scoped(&index, source, 4, "value", 3);
}

#[test]
fn a_reopened_namespace_can_hide_an_outer_alias() {
    let source = "using Number = int;
namespace lib { int& Number(int&); }
namespace lib {
    int run(int *value) {
        if (Number(*value) = 7)
            return *value;
        return *value;
    }
}";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    assert_scoped(&index, source, 5, "value", 4);
    assert_scoped(&index, source, 6, "value", 4);
    assert_scoped(&index, source, 7, "value", 4);
}

#[test]
fn condition_lookup_follows_namespace_parents_and_reopenings() {
    for (before, opening) in [
        ("", "namespace detail { namespace { int& Number(int&); }"),
        (
            "namespace detail { int& Number(int&); }",
            "namespace detail::reader {",
        ),
        (
            "namespace detail::reader { int& Number(int&); }",
            "namespace detail { namespace reader {",
        ),
        (
            "namespace detail { namespace { int& Number(int&); } }",
            "namespace detail::reader::impl {",
        ),
        (
            "namespace detail::inline api { int& Number(int&); }",
            "namespace detail::reader {",
        ),
        (
            "namespace detail { namespace api {} using namespace api; namespace api { int& Number(int&); } }",
            "namespace detail::reader {",
        ),
        (
            "namespace detail::api { int& Number(int&); } namespace detail { namespace impl = api; }",
            "namespace detail::reader { using namespace impl;",
        ),
        (
            "namespace detail::api { int& Number(int&); } namespace detail::reader { using namespace api; }",
            "namespace detail::reader {",
        ),
    ] {
        let close = "}".repeat(opening.matches('{').count() - opening.matches('}').count());
        let source = format!(
            "struct Number {{}};
{before}
{opening}
int run(int *value) {{
    if (Number(*value) = 7)
        return *value;
    return *value;
}}
{close}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for line in [5, 6, 7] {
            assert_scoped(&index, &source, line, "value", 4);
        }
    }
}

#[test]
fn condition_lookup_respects_nearer_types_and_declaration_order() {
    for (before, local, after) in [
        (
            "namespace detail { namespace { using Number = int; } }",
            "",
            "",
        ),
        (
            "namespace detail { using Number = int; }",
            "",
            "namespace detail::reader { int& Number(int&); }",
        ),
        (
            "namespace detail { namespace { int& Number(int&); } }",
            "using Number = int;",
            "",
        ),
        (
            "namespace other::reader { namespace { int& Number(int&); } } namespace detail { using Number = int; }",
            "",
            "",
        ),
    ] {
        let source = format!(
            "int& Number(int&);
{before}
namespace detail::reader {{ {local}
int run(int *value, int *next) {{
    if (Number (*value) = next)
        return *value;
    return *value;
}}
}}
{after}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for (line, target) in [(5, 5), (6, 5), (7, 4)] {
            assert_scoped(&index, &source, line, "value", target);
        }
    }
}

#[test]
fn a_nearer_class_hides_a_namespace_in_a_using_declaration() {
    let source = "namespace api { using Number = int; }
namespace detail {
    struct api { static int& Number(int&); };
    struct Reader : api {
        using api::Number;
        int run(int *value) {
            if (Number(*value) = 7)
                return *value;
            return *value;
        }
    };
}";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for line in [7, 8, 9] {
        assert_scoped(&index, source, line, "value", 6);
    }
}

#[test]
fn a_later_member_alias_hides_an_outer_function() {
    let source = "int& Number(int&);
struct Reader {
    int run(int *value, int *next) {
        if (Number(*value) = next)
            return *value;
        return *value;
    }
    using Number = int;
};";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    assert_scoped(&index, source, 5, "value", 4);
    assert_scoped(&index, source, 6, "value", 3);
}

#[test]
fn condition_type_hides_callable_only_in_its_scope() {
    for (template, local) in [
        ("", "struct Number { int n; };"),
        ("", "class Number {};"),
        ("", "enum class Number { one };"),
        ("", "union Number { int n; };"),
        ("template<class Number>", ""),
        ("template<typename Number = int>", ""),
    ] {
        let source = format!(
            "using Number = int;
struct Reader {{
    int& Number(int&);
    {template} int run(int *value) {{
        {local}
        Number next{{}};
        if (Number (*value) = &next)
            return value != nullptr;
        return *value;
    }}
}};"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        assert_scoped(&index, &source, 8, "value", 7);
        assert_scoped(&index, &source, 9, "value", 4);
    }
}

#[test]
fn condition_namespace_directives_reach_the_enclosing_namespace() {
    for (prefix, local) in [
        (
            "namespace api { int& Number(int&); } using namespace api;",
            "",
        ),
        ("inline namespace api { int& Number(int&); }", ""),
        (
            "namespace api { int& Number(int&); } namespace a = api;",
            "using namespace a;",
        ),
        (
            "namespace api { int& Number(int&); }",
            "using namespace api;",
        ),
    ] {
        let source = format!(
            "using Number = int;
namespace detail {{
    {prefix}
    int run(int *value) {{
        {local}
        if (Number(*value) = 7)
            return *value;
        return *value;
    }}
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for line in [6, 7, 8] {
            assert_scoped(&index, &source, line, "value", 4);
        }
    }
}

#[test]
fn block_type_and_namespace_directive_expire_before_the_next_condition() {
    for local in ["struct Number {};", "using namespace api;"] {
        let source = format!(
            "int& Number(int&);
namespace detail {{
    namespace api {{ using Number = int; }}
    int run(int *value) {{
        if (Number(*value) = 1) return 1;
        {{ {local}
            Number next{{}};
            for (; Number (*value) = &next; )
                return value != nullptr;
        }}
        if (Number(*value) = 2)
            return *value;
        return *value;
    }}
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for (line, target) in [(5, 4), (9, 8), (11, 4), (12, 4), (13, 4)] {
            assert_scoped(&index, &source, line, "value", target);
        }
    }
}

#[test]
fn type_uses_and_distant_directives_leave_nearer_callables_visible() {
    let source = "struct Number {};
namespace api { using Number = int; }
namespace detail {
    int& Number(int&);
    int run(int *value) {
        using namespace api;
        struct Number make();
        struct Number item;
        if (Number(*value) = 7)
            return *value;
        return *value;
    }
}";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for line in [9, 10, 11] {
        assert_scoped(&index, source, line, "value", 5);
    }
}

#[test]
fn incomplete_directive_target_keeps_both_condition_candidates() {
    for (before, after) in [
        (
            "namespace api {}",
            "namespace api { using namespace unknown; }",
        ),
        (
            "namespace impl { int& Number(int&); } namespace api { using namespace impl; }",
            "",
        ),
        ("", ""),
    ] {
        let source = format!(
            "using Number = int;
namespace detail {{
    {before}
    using namespace api;
    {after}
    int run(int *value) {{
        if (Number(*value) = 7)
            return *value;
        return *value;
    }}
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        let answer = index.lookup("run.h", 8, 21);
        assert!(
            matches!(&answer, Answer::Matches { targets, .. }
        if targets.len() == 2 && [6,7].iter().all(|line| targets.iter().any(|t| t.span.line == *line))),
            "{answer:?}"
        );
        assert_scoped(&index, &source, 9, "value", 6);
    }
}

#[test]
fn condition_lookup_observes_the_end_of_a_function_macro() {
    for end in [
        "#undef Number",
        "# undef  Number // end",
        "#undef Number /* end */",
        "#undef Number//end",
        "#undef Number// now unused /*",
        "#undef Number/**/",
        "#undef/**/Number//ok",
        "#/**/undef Number",
        "# /* old */ /**/undef/**/Number//done",
        "#/**/undef Number/**/",
    ] {
        let source = format!(
            "using Number = int;
#define Number(x) (x)
int first(int *value) {{
    if (Number(*value) = 7)
        return *value;
    return *value;
}}
{end}
int second(int *value, int *next) {{
    if (Number (*value) = next)
        return *value;
    return *value;
}}
#define Number(x) (x)
int third(int *value) {{
    if (Number(*value) = 7)
        return *value;
    return *value;
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for (line, target) in [(5, 3), (11, 10), (12, 9), (17, 15)] {
            assert_scoped(&index, &source, line, "value", target);
        }
    }
}

#[test]
fn a_conditional_macro_change_does_not_prove_a_call() {
    for directive in [
        "#define Number(x) (x)\n#if BUILDER\n#undef Number\n#endif",
        "#define Number(x) (x)\n#if BUILDER\n#/**/undef Number\n#endif",
        "#define Number(x) (x)\n#/**/if BUILDER\n#/**/undef Number\n#/**/endif",
        "#ifdef BUILDER\n#define Number(x) (x)\n#endif\n// end",
    ] {
        let header = format!(
            "using Number = int;
{directive}
int run(int *value, int *next) {{
    if (Number (*value) = 0)
        return *value;
    return *value;
}}"
        );
        let (index, _) = build(&[("run.h", header.as_bytes())], Budgets::default());
        let answer = index.lookup("run.h", 8, 17);
        assert!(
            matches!(&answer, Answer::Matches { badge: Badge::BestMatches, targets, .. }
            if targets.len() == 2 && [6, 7].iter().all(|line| targets.iter().any(|t| t.span.line == *line))),
            "{header} got {answer:?}"
        );
        assert_scoped(&index, &header, 9, "value", 6);
    }
}

#[test]
fn condition_qualifier_sees_visible_namespace_directives_in_both_directions() {
    for (outer, inner, rhs, target) in [
        ("using Number = int;", "int& Number(int&);", "7", 4),
        ("int& Number(int&);", "using Number = int;", "next", 6),
    ] {
        for (nesting, at_namespace, at_block, qualifier) in [
            ("namespace local", "using namespace local;", "", "api"),
            (
                "namespace local",
                "using namespace local;",
                "",
                "reader::api",
            ),
            (
                "namespace local",
                "using namespace local;",
                "using namespace local;",
                "api",
            ),
            ("namespace local", "", "using namespace local;", "api"),
            (
                "namespace local",
                "using namespace local; namespace pick = api;",
                "",
                "pick",
            ),
            ("inline namespace v1 { inline namespace v2", "", "", "api"),
            ("namespace { namespace", "", "", "api"),
        ] {
            let close = if nesting.contains('{') { "}" } else { "" };
            let source = format!(
                "namespace api {{ {outer} }}
namespace detail {{ {nesting} {{ namespace api {{ {inner} }} }} {close} }}
namespace detail::reader {{ {at_namespace}
int run(int *value, int *next) {{
    {at_block} using {qualifier}::Number;
    if (Number(*value) = {rhs})
        return *value;
    return *value;
}}
}}"
            );
            let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
            for line in [6, 7] {
                assert_scoped(&index, &source, line, "value", target);
            }
            assert_scoped(&index, &source, 8, "value", 4);
        }
    }
}

#[test]
fn condition_qualifier_uses_the_directives_in_scope_at_the_using_declaration() {
    for (before, local) in [
        ("namespace detail::other { using namespace local; }", ""),
        ("", "{ using namespace local; }"),
        ("", "using namespace distant;"),
        (
            "namespace detail::reader::api { using Number = int; }",
            "using namespace local;",
        ),
    ] {
        let source = format!(
            "namespace detail::api {{ using Number = int; }}
namespace detail::local::api {{ int& Number(int&); }}
namespace distant::api {{ int& Number(int&); }}
{before}
namespace detail::reader {{
int run(int *value, int *next) {{
    {local} using api::Number;
    using namespace local;
    if (Number(*value) = next)
        return *value;
    return *value;
}}
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        assert_scoped(&index, &source, 10, "value", 9);
        assert_scoped(&index, &source, 11, "value", 6);
    }
}

#[test]
fn uncertain_qualifier_never_falls_back_to_a_unique_outer_owner() {
    for imports in [
        "using namespace missing;",
        "namespace a { namespace api = ::api; } namespace b { namespace api = other; } using namespace a; using namespace b;",
        "namespace a {} namespace b { using namespace a; } namespace a { using namespace b; } using namespace a;",
    ] {
        let source = format!(
            "namespace api {{ using Number = int; }}
namespace other {{ int& Number(int&); }}
namespace detail {{ {imports}
using api::Number;
int run(int *value) {{
    if (Number(*value) = 7)
        return *value;
    return *value;
}}
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        let answer = index.lookup("run.h", 7, 17);
        assert!(
            matches!(&answer, Answer::Matches { targets, .. }
            if [5, 6].iter().all(|line| targets.iter().any(|t| t.span.line == *line))),
            "{source} got {answer:?}"
        );
        assert_scoped(&index, &source, 8, "value", 5);
    }
}

#[test]
fn out_of_line_definitions_search_their_owner_before_outer_imports() {
    for (far, near, rhs, expected) in [
        ("using Number = int;", "int& Number(int&);", "7", 4),
        ("int& Number(int&);", "using Number = int;", "next", 6),
    ] {
        let directive = "using namespace fallback; using api::Number;";
        for (owner, declaration, outer, local) in [
            ("detail", "int run(int*, int*);", "fallback::api", directive),
            (
                "detail",
                "int run(int*, int*);",
                "api",
                "using api::Number;",
            ),
            (
                "detail::Reader",
                "struct Reader; struct Reader { static int run(int*, int*); };",
                "fallback::api",
                directive,
            ),
            (
                "d::Reader",
                "struct Reader { int run(int*, int*); };",
                "api",
                "namespace pick = api; using pick::Number;",
            ),
            (
                "detail::nested::Reader",
                "namespace nested { struct Reader { int run(int*, int*); }; }",
                "fallback::api",
                directive,
            ),
            (
                "detail::nested",
                "namespace nested { int run(int*, int*); }",
                "api",
                "using namespace api;",
            ),
        ] {
            for (start, end) in [("if (", ")"), ("while (", ")"), ("for (; ", "; )")] {
                let source = format!(
                    "namespace {outer} {{ {far} }}
namespace detail::api {{ {near} }}
namespace detail {{ {declaration} }} namespace d = detail;
int {owner}::run(int *value, int *next) {{
    {local}
    {start}Number(*value) = {rhs}{end}
        return *value;
    return *value;
}}"
                );
                let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
                for line in [6, 7] {
                    assert_scoped(&index, &source, line, "value", expected);
                }
                assert_scoped(&index, &source, 8, "value", 4);
            }
        }
    }
}

#[test]
fn uncertain_definition_owner_does_not_expose_a_global_qualifier() {
    for (prefix, owner, end) in [
        ("", "missing", "}"),
        ("namespace d = missing;", "d", "}"),
        ("struct Reader;", "Reader", "}"),
        (
            "struct Reader : External { int run(int*); };",
            "Reader",
            "}",
        ),
        (
            "struct Reader { int run(int*); }; using R = Reader;",
            "R",
            "}",
        ),
        (
            "namespace detail { int run(int*); }\n#define api other",
            "detail",
            "}",
        ),
        ("namespace detail { int run(int*); }", "detail", ""),
        (
            "namespace detail { int run(int*); }\n#define detail other",
            "detail",
            "}",
        ),
    ] {
        let source = format!(
            "namespace api {{ using Number = int; }}
{prefix}
int {owner}::run(int *value) {{
    using api::Number;
    if (Number(*value) = 7)
        return *value;
    return *value;
{end}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        let line = prefix.lines().count().max(1) as u32 + 2;
        let answer = index.lookup("run.h", line + 3, 17);
        assert!(
            matches!(&answer, Answer::Matches { targets, .. }
            if [line, line + 2].iter().all(|l| targets.iter().any(|t| t.span.line == *l))),
            "{source} got {answer:?}"
        );
    }
}

#[test]
fn out_of_line_block_directive_contributes_at_the_common_namespace() {
    for import in [
        "using namespace local; using api::Number;",
        "namespace src = local; using namespace src; using api::Number;",
    ] {
        let source = format!(
            "namespace api {{ using Number = int; }}
namespace detail::local::api {{ int& Number(int&); }}
namespace detail::inner {{ struct Reader; }}
namespace detail {{ namespace inner {{ struct Reader {{ int run(int*); }}; }} }}
int detail::inner::Reader::run(int *value) {{
    {import}
    if (Number(*value) = 7)
        return *value;
    return *value;
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for line in [7, 8, 9] {
            assert_scoped(&index, &source, line, "value", 5);
        }
    }
}

#[test]
fn function_template_parameters_hide_outer_condition_names() {
    for (near, far, rhs, expected) in [
        ("class Number", "int& Number(int&);", "&next", 5),
        ("auto Number", "using Number = int;", "7", 3),
        ("int& (*Number)(int&)", "using Number = int;", "7", 3),
        ("int (*F)(int Number)", "using Number = int;", "&next", 5),
        ("int (&F)(int Number)", "using Number = int;", "&next", 5),
    ] {
        for (declaration, owner) in [
            ("template<P> int run(int*);", "detail"),
            ("template<P> int run(int*);", "d"),
            ("struct R { template<P> int run(int*); };", "d::R"),
            ("struct R { FAR template<P> int run(int*); };", "detail::R"),
        ] {
            let declaration = declaration
                .replace("<P>", &format!("<{near}>"))
                .replace("FAR", far);
            for (start, end) in [("if (", ")"), ("while (", ")"), ("for (; ", "; )")] {
                let source = format!(
                    "namespace detail {{ {far} {declaration} }} namespace d = detail;
template<{near}>
int {owner}::run(int *value) {{
    int next = 9;
    {start}Number(*value) = {rhs}{end}
        return *value;
    return *value;
}}"
                );
                for path in ["run.cpp", "run.h"] {
                    let (index, _) = build(&[(path, source.as_bytes())], Budgets::default());
                    let lines: Vec<_> = source.lines().collect();
                    let column = |n: u32| lines[n as usize - 1].find("value").unwrap() as u32 + 1;
                    for (line, target) in [(5, expected), (6, expected), (7, 3)] {
                        let answer = index.lookup(path, line, column(line));
                        assert!(
                            matches!(&answer, Answer::Jump { target: t, badge: Badge::Scoped }
                            if (t.path, t.span.line, t.span.columns[0]) == (path, target, column(target))),
                            "{path} {source} at {line} got {answer:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn callback_parameters_expire_before_the_enclosing_function_body() {
    for callback in [
        "int (*f)(int Number)",
        "int (&f)(int Number)",
        "int (*f)(int (*g)(int Number))",
        "int (*f)(int Number) = nullptr",
    ] {
        let source = format!(
            "using Number = int;
int run(int *value, {callback}) {{
    int next = 9;
    if (Number (*value) = &next)
        return *value;
    return *value;
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        assert_scoped(&index, &source, 4, "value", 4);
        assert_scoped(&index, &source, 5, "value", 4);
        assert_scoped(&index, &source, 6, "value", 2);
    }
}

#[test]
fn prototype_names_do_not_escape_local_or_returned_function_types() {
    for (function, local) in [
        ("int run(int *value)", "using Fn = int (*)(int Number);"),
        ("int run(int *value)", "typedef int Fn(int Number);"),
        ("int run(int *value)", "int (*f)(int Number);"),
        ("int (*run(int *value))(int Number)", ""),
        ("auto run(int *value) -> int (*)(int Number)", ""),
    ] {
        let source = format!(
            "using Number = int;
{function} {{
    {local}
    int next = 9;
    if (Number (*value) = &next)
        *value = 1;
    *value = 2;
    return 0;
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        assert_scoped(&index, &source, 6, "value", 5);
        assert_scoped(&index, &source, 7, "value", 2);
    }
}

#[test]
fn a_callback_argument_cannot_shadow_a_value_in_the_enclosing_body() {
    let source = "namespace detail {
int run(int value,
        int (*callback)(int value)) {
    return value;
}
}";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    assert_scoped(&index, source, 4, "value", 2);
}

#[test]
fn callback_parameters_cover_their_own_function_declarator_suffix() {
    for (param, suffix) in [
        ("auto (*callback)(int value)", "-> decltype(value)"),
        ("auto (&callback)(int value)", "-> decltype(value)"),
        (
            "int (*callback)(int value)",
            "noexcept(sizeof(value) == sizeof(int))",
        ),
    ] {
        let source = format!(
            "namespace api {{
int run(long value,
        {param}
            {suffix}) {{
    return value + callback(2);
}}
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        assert_scoped(&index, &source, 4, "value", 3);
        assert_scoped(&index, &source, 5, "value", 2);
    }
}

#[test]
fn local_function_type_parameters_are_visible_only_after_their_declaration() {
    for prefix in [
        "using F = auto (*)(",
        "auto callback(",
        "auto (*f)(",
        "typedef auto (*F)(",
    ] {
        let source = format!(
            "namespace api {{
int run(long value) {{
    {prefix}decltype(value) first,
        int value,
        decltype(value) last)
        noexcept(sizeof(value) == sizeof(int))
        -> decltype(value);
    return value;
}}
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for (line, target) in [(3, 2), (4, 4), (5, 4), (6, 4), (7, 4), (8, 2)] {
            assert_scoped(&index, &source, line, "value", target);
        }
    }
}

#[test]
fn typedef_return_types_end_before_the_next_declaration() {
    for declarator in ["(*Fn)", "Fn"] {
        let source = format!(
            "int run(long value) {{
    typedef auto {declarator}(int value)
        -> decltype(value);
    typedef int (*Next)(int value)
        /* check */ noexcept(sizeof(value) == sizeof(int));
    return value;
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for (line, target) in [(3, 2), (5, 4), (6, 1)] {
            assert_scoped(&index, &source, line, "value", target);
        }
    }
}

#[test]
fn returned_function_types_see_the_original_parameters_until_shadowed() {
    let source = "int run(long value) {
    int (*callback(int value))(
        decltype(value) first,
        short value,
        decltype(value) last);
    return value;
}";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for (line, target) in [(3, 2), (5, 4), (6, 1)] {
        assert_scoped(&index, source, line, "value", target);
    }
}

#[test]
fn defaulted_and_pack_parameters_stay_with_their_prototype() {
    let source = "template<class... T>
int run(long value,
        auto (*callback)(T&... value)
            -> decltype(sizeof...(value))) {
    auto local(int value = 1,
               int last = sizeof(value))
        -> decltype(value);
    return value;
}";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for (line, target) in [(4, 3), (6, 5), (7, 5), (8, 2)] {
        assert_scoped(&index, source, line, "value", target);
    }
}

#[test]
fn a_later_defaulted_parameter_does_not_hide_an_earlier_type_expression() {
    let source = "long value;
auto run(decltype(value) first,
         int value = 1)
    -> decltype(value) {
    return value;
}";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for (line, target) in [(2, 1), (4, 3), (5, 3)] {
        assert_scoped(&index, source, line, "value", target);
    }
}

#[test]
fn condition_template_parameters_stay_in_their_own_scope() {
    for (outer, template, expected) in [
        ("int& Number(int&);", "class Number = int", 4),
        ("using Number = int;", "auto Number = identity", 3),
        ("int& Number(int&);", "class Number, auto... Rest", 4),
        ("using Number = int;", "auto Number, class... Rest", 3),
        ("int& Number(int&);", "template<int Number> class F", 3),
        ("using Number = int;", "template<class Number> class F", 4),
        ("int& Number(int&);", "class T = api::Number", 3),
        ("using Number = int;", "auto N = api::NumberValue", 4),
        ("int& Number(int&);", "class Number, class T = Number", 4),
        ("using Number = int;", "auto Number, auto F = Number", 3),
    ] {
        let source = format!(
            "namespace api {{ using Number = int; constexpr int NumberValue = 1; }}
int& identity(int&); {outer}
template<{template}> int run(int value) {{
    switch (Number(value) = 7) {{
        case 7: return value;
    }}
    return value;
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for line in [4, 5] {
            assert_scoped(&index, &source, line, "value", expected);
        }
        assert_scoped(&index, &source, 7, "value", 3);
    }
}

#[test]
fn dependent_condition_owners_keep_both_interpretations() {
    for (outer, signature, rhs, end) in [
        (
            "namespace api { using Number = int; }",
            "template<class api> struct R : api { using api::Number; int run(int *value) {",
            "7",
            "};",
        ),
        (
            "namespace api { int& Number(int&); }",
            "template<class api> struct R : api { using typename api::Number; int run(int *value) {",
            "nullptr",
            "};",
        ),
        (
            "template<class T> struct R { template<auto F> int run(int*); };",
            "template<class Number> template<auto F> int R<Number>::run(int *value) {",
            "nullptr",
            "",
        ),
        (
            "template<class T> struct R { template<auto F> int run(int*); };",
            "template<class T> template<auto Number> int R<T>::run(int *value) {",
            "7",
            "",
        ),
    ] {
        let source = format!(
            "{outer}
{signature}
    if (Number(*value) = {rhs})
        return *value;
    return *value;
}}{end}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        let answer = index.lookup("run.h", 4, 17);
        assert!(
            matches!(&answer, Answer::Matches { targets, .. }
            if [2, 3].iter().all(|line| targets.iter().any(|t| t.span.line == *line))),
            "{source} got {answer:?}"
        );
        assert_scoped(&index, &source, 5, "value", 2);
    }
}

#[test]
fn a_lambda_in_a_fold_sees_the_enclosing_parameter_pack() {
    for (kind, far, rhs, expected) in [
        ("class", "int& Number(int&);", "&next", 6),
        ("auto", "using Number = int;", "7", 3),
    ] {
        let source = format!(
            "namespace detail {{ {far} template<{kind}... Number> int run(int*); }}
template<{kind}... Number>
int detail::run(int *value) {{
    return ([&] {{
        int next = 7;
        if (Number(*value) = {rhs})
            return *value;
        return *value;
    }}(), ...);
}}"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for line in [6, 7] {
            assert_scoped(&index, &source, line, "value", expected);
        }
        assert_scoped(&index, &source, 8, "value", 3);
    }
}

#[test]
fn member_typedef_parameters_shadow_fields_only_in_their_own_declarator() {
    for (container, name) in [("struct", "(*F)"), ("class", "F"), ("struct", "(&F)")] {
        for (ty, suffix) in [
            ("auto", "-> decltype(value)"),
            ("int", "noexcept(sizeof(value) == sizeof(int))"),
            (
                "auto",
                "noexcept(sizeof(value) == sizeof(int)) -> decltype(value)",
            ),
        ] {
            let source = format!(
                "{container} Reader {{
    long value;
    typedef {ty} {name}(int value)
        {suffix};
    long read(){{return value;}}
    using Alias = F;
}};"
            );
            let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
            for (pos, _) in suffix.match_indices("value") {
                let answer = index.lookup("run.h", 4, 9 + pos as u32);
                let Answer::Jump {
                    target,
                    badge: Badge::Scoped,
                } = &answer
                else {
                    panic!("{source}: {answer:?}");
                };
                assert_eq!(target.span.line, 3, "{source}: {target:?}");
                assert_eq!(
                    target.span.columns[0],
                    source.lines().nth(2).unwrap().find("value").unwrap() as u32 + 1
                );
            }
            assert_scoped(&index, &source, 5, "value", 2);
            let answer = index.lookup("run.h", 6, 19);
            let Answer::Jump { target, .. } = &answer else {
                panic!("{source}: {answer:?}")
            };
            assert_eq!(target.span.line, 3);
            assert_eq!(target.kind, Some(rvw_intelligence::navigation::Kind::Type));
        }
    }
}

#[test]
fn nested_callback_typedefs_keep_separate_parameters_and_aliases() {
    let source = "class Outer {
    struct Reader {
        long value;
        typedef auto (*F)(short value,
            auto (*child)(int value)
                -> decltype(value))
            noexcept(sizeof(value) == sizeof(short))
            -> decltype(value);
        F callback;
        long read(){return value;}
    };
};";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for (line, target) in [(6, 5), (7, 4), (8, 4), (10, 3)] {
        assert_scoped(&index, source, line, "value", target);
    }
    assert_scoped(&index, source, 9, "F", 4);
}

#[test]
fn qualified_template_callbacks_keep_their_parameter_positions() {
    let source = "namespace api {
template<class T> struct Reader {
    long value;
    typedef auto (api::Reader<long>::*F)(int value) const
        noexcept(sizeof(value) == sizeof(int))
        -> decltype(value);
    long read() const {return value;}
};
}";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for (line, expected) in [(5, 4), (6, 4), (7, 3)] {
        assert_scoped(&index, source, line, "value", expected);
    }
}

#[test]
fn attributes_do_not_hide_callback_aliases() {
    for decl in [
        "[[maybe_unused]] typedef auto (*F)(int value)",
        "typedef auto (*F [[maybe_unused]])(int value)",
        "[[maybe_unused]] typedef auto (Reader::*F)(int value) const",
        "typedef auto (Reader:: /* owner */ *F)(int value) const",
    ] {
        let source = format!(
            "struct Reader {{
    long value;
    {decl}
        noexcept(sizeof(value) == sizeof(int))
        -> decltype(value);
    using Alias = F;
    long read() const {{return value;}}
}};"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for (line, expected) in [(4, 3), (5, 3), (7, 2)] {
            assert_scoped(&index, &source, line, "value", expected);
        }
        let answer = index.lookup("run.h", 6, 19);
        let Answer::Jump { target, .. } = &answer else {
            panic!("{source} got {answer:?}")
        };
        assert_eq!(
            target.kind,
            Some(rvw_intelligence::navigation::Kind::Type),
            "{source}"
        );
        assert_eq!(target.span.line, 3);
    }
}

#[test]
fn sibling_callback_typedefs_keep_their_own_parameters_and_type_names() {
    for (first, second) in [
        ("value", "(*F)"),
        ("value", "(Reader::*F)"),
        ("value", "F"),
        ("double{value}", "(Reader::*F)"),
    ] {
        let source = format!(
            "struct Reader {{
    long value;
    typedef auto (*A)(double value)
        -> decltype({first}),
        {second}(int value)
        noexcept(sizeof(value) == sizeof(int))
        -> decltype(value);
    long read() const {{return value;}}
    using First = A;
    using Second = F;
}};"
        );
        let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
        for (line, expected) in [(4, 3), (6, 5), (7, 5), (8, 2)] {
            assert_scoped(&index, &source, line, "value", expected);
        }
        for (line, column, expected) in [(9, 19, 3), (10, 20, 5)] {
            let answer = index.lookup("run.h", line, column);
            let Answer::Jump { target, .. } = &answer else {
                panic!("{source} at {line}:{column} got {answer:?}")
            };
            assert_eq!(target.kind, Some(rvw_intelligence::navigation::Kind::Type));
            assert_eq!(target.span.line, expected);
        }
    }
}

#[test]
fn qualified_member_function_types_keep_their_local_parameters() {
    for name in ["F", "(Reader::*F)", "(api::Reader::*F)"] {
        for qualifier in ["", "const", "volatile", "&", "&&", "const /* note */ &"] {
            let source = format!(
                "namespace api {{
struct Reader {{
    long value;
    typedef auto {name}(int value) {qualifier}
        noexcept(sizeof(value) == sizeof(int))
        -> decltype(value);
    using Check = F;
    long read(){{return value;}}
}};
}}"
            );
            let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
            for (line, expected) in [(5, 4), (6, 4), (8, 3)] {
                assert_scoped(&index, &source, line, "value", expected);
            }
            assert_scoped(&index, &source, 7, "F", 4);
        }
    }
}

#[test]
fn unverified_typedef_suffix_does_not_introduce_a_parameter() {
    let source = "struct Reader {
    long value;
    typedef auto (*Bad)(int value)
        noexcept(sizeof(value) == ) -> decltype(value);
    typedef auto (*Good)(int value)
        -> decltype(value);
    long read(){return value;}
    Good callback;
};";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for (pos, _) in source.lines().nth(3).unwrap().match_indices("value") {
        let answer = index.lookup("run.h", 4, pos as u32 + 1);
        assert!(!matches!(answer, Answer::Jump { .. }), "{answer:?}");
    }
    assert_scoped(&index, source, 6, "value", 5);
    assert_scoped(&index, source, 7, "value", 2);
    assert_scoped(&index, source, 8, "Good", 5);
}

#[test]
fn braced_expressions_stay_inside_the_callback_declaration() {
    for suffix in [
        "noexcept(sizeof(value) == sizeof(int)) -> decltype(int{value})",
        "noexcept(noexcept(int{value})) -> decltype(value)",
        "-> decltype(int{value})",
        "-> decltype([] { return 1; }() + value)",
        "-> decltype([] { typedef int T; return T{}; }() + value)",
        "noexcept(requires { int{value}; }) -> decltype(value)",
    ] {
        let source = format!(
            "struct Reader {{
    long value;
    typedef auto (*F)(int value)
        {suffix};
    long read() const {{ return value; }}
    using Alias = F;
}};"
        );
        let (index, _) = build(
            &[
                ("run.h", source.as_bytes()),
                ("other.h", b"struct Other { typedef void (*F)(int); };"),
            ],
            Budgets::default(),
        );
        for (pos, _) in suffix.match_indices("value") {
            let answer = index.lookup("run.h", 4, 9 + pos as u32);
            let Answer::Jump {
                target,
                badge: Badge::Scoped,
            } = &answer
            else {
                panic!("{source} at 4:{} got {answer:?}", 9 + pos)
            };
            assert_eq!(
                (target.path, target.span.line, target.span.columns[0]),
                ("run.h", 3, 27),
                "{source}"
            );
        }
        assert_scoped(&index, &source, 5, "value", 2);
        assert_scoped(&index, &source, 6, "F", 3);
    }
}

#[test]
fn callback_typedef_inside_a_lambda_has_its_own_parameter_scope() {
    for path in ["example.h", "example.cpp"] {
        for outer in ["[]", "[](long value)"] {
            let source = format!(
                "long value;
typedef decltype({outer} {{
    typedef auto (*F)(int value)
        noexcept(sizeof(value) == sizeof(int)) -> decltype(value);
    F cb = nullptr;
    return cb;
}}) Maker;"
            );
            let (index, _) = build(&[(path, source.as_bytes())], Budgets::default());
            for (line, col, expected) in [(4, 25, (3, 27)), (4, 60, (3, 27)), (5, 5, (3, 20))] {
                let answer = index.lookup(path, line, col);
                let Answer::Jump {
                    target,
                    badge: Badge::Scoped,
                } = &answer
                else {
                    panic!("{source} at {line}:{col} got {answer:?}");
                };
                assert_eq!(
                    (target.span.line, target.span.columns[0]),
                    expected,
                    "{answer:?}"
                );
            }
        }
    }
}

#[test]
fn nested_callbacks_resume_each_enclosing_declaration() {
    let source = "long value;
typedef auto (*Outer)(int value)
    -> decltype([] {
        typedef auto (*Middle)(short value)
            -> decltype([] {
                typedef auto (*Inner)(int value)
                    noexcept(sizeof(value) > 0)
                    -> decltype(int{value});
                Inner i = nullptr;
                return 1;
            }() + value);
        typedef auto (*Next)(double value)
            -> decltype(value);
        Middle m = nullptr;
        Next n = nullptr;
        return 2;
    }() + value);
Outer o = nullptr;
long read() { return value; }";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for (line, goal) in [(7, 6), (8, 6), (11, 4), (13, 12), (17, 2), (19, 1)] {
        assert_scoped(&index, source, line, "value", goal);
    }
    for (line, name, goal) in [
        (9, "Inner", 6),
        (14, "Middle", 4),
        (15, "Next", 12),
        (18, "Outer", 2),
    ] {
        assert_scoped(&index, source, line, name, goal);
    }
}

#[test]
fn damaged_nested_callback_does_not_hide_its_sibling_or_enclosing_parameter() {
    let source = "long value;
typedef auto (*Outer)(int value)
    -> decltype([] {
        typedef auto (*Bad)(short value)
            noexcept(sizeof(value) == ) -> decltype(value);
        typedef auto (*Good)(double value)
            -> decltype(value);
        Good g = nullptr;
        return 2;
    }() + value);
Outer o = nullptr;";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for (pos, _) in source.lines().nth(4).unwrap().match_indices("value") {
        let answer = index.lookup("run.h", 5, pos as u32 + 1);
        assert!(!matches!(answer, Answer::Jump { .. }), "{answer:?}");
    }
    assert_scoped(&index, source, 7, "value", 6);
    assert_scoped(&index, source, 8, "Good", 6);
    assert_scoped(&index, source, 10, "value", 2);
    assert_scoped(&index, source, 11, "Outer", 2);
}

#[test]
fn errors_inside_a_lambda_do_not_truncate_its_enclosing_callback() {
    // The grammar reports an error on the type arguments to __is_same.
    let source = "long value;
typedef auto (*Maker)(long value)
    noexcept(sizeof(value)>0) -> decltype([] {
        typedef auto (*F)(double value)
            -> decltype(double{value}),
            (*G)(int value)
            -> decltype(int{value});
        F x = nullptr;
        G y = nullptr;
        static_assert(__is_same(decltype(x(1)), double));
        return 0L;
    }() + value);
using Check = Maker;";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    for (line, goal) in [(3, 2), (5, 4), (7, 6), (12, 2)] {
        assert_scoped(&index, source, line, "value", goal);
    }
    assert_scoped(&index, source, 8, "F", 4);
    assert_scoped(&index, source, 9, "G", 6);
    assert_scoped(&index, source, 13, "Maker", 2);
}

#[test]
fn omitting_a_failed_suffix_preserves_callbacks_in_the_parameter_list() {
    let source = "long value;
typedef auto (*Outer)(decltype([] {
    typedef auto (*Inner)(short value)
        noexcept(sizeof(value) > 0)
        -> decltype(value);
    Inner i = nullptr;
    return 1;
}()) value)
    noexcept(sizeof(value) == ) -> decltype(value);
long read() { return value; }";
    let (index, _) = build(&[("run.h", source.as_bytes())], Budgets::default());
    assert_scoped(&index, source, 4, "value", 3);
    assert_scoped(&index, source, 5, "value", 3);
    assert_scoped(&index, source, 6, "Inner", 3);
    for (pos, _) in source.lines().nth(8).unwrap().match_indices("value") {
        let answer = index.lookup("run.h", 9, pos as u32 + 1);
        assert!(!matches!(answer, Answer::Jump { .. }), "{answer:?}");
    }
    assert_scoped(&index, source, 10, "value", 1);
}
