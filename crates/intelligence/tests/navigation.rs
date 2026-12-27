use rvw_intelligence::{
    Grammar,
    navigation::{Answer, Badge, Candidates, GoManifest, Index, RustIncludes, UnreadFile},
};
use std::time::{Duration, Instant};

fn add(index: &mut Index, path: &str, source: &str, changed: bool) {
    let grammar = Grammar::indexed(path, "").unwrap();
    let symbols = grammar
        .symbols(source, Instant::now() + Duration::from_secs(5))
        .unwrap();
    index.insert(path.into(), symbols.into(), changed)
}

fn lookup<'a>(index: &'a Index, path: &str, source: &str, name: &str) -> Answer<'a> {
    let (before, _) = source.rsplit_once(name).unwrap();
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
    index.lookup(path, line, column)
}

#[test]
fn preloaded_choices_keep_lookup_order_and_share_repeat_calls() {
    let mut index = Index::default();
    let path = "src/caller.ts";
    add(
        &mut index,
        path,
        "obj.get();\nobj.set();\nobj.get();\nobj.unknown();",
        false,
    );
    for n in 0..80 {
        add(
            &mut index,
            &format!("src/type{n}.ts"),
            "export class Owner { get() {} set() {} }",
            n == 79,
        );
    }
    let mut page = Candidates::default();
    let mut ids = Vec::new();
    for name in index.identifiers(path, 0) {
        let link = name.preload(&mut page);
        if link.span.columns[0] != 5 {
            continue;
        }
        let at = index.lookup(path, link.span.line, link.span.columns[0]);
        if link.span.line == 4 {
            assert!(matches!(link.answer, Answer::None));
            continue;
        }
        let Answer::Candidates { id } = link.answer else {
            panic!("{link:?}")
        };
        ids.push(id);
        let answer = &page.answers()[id];
        assert!(
            matches!(answer, Answer::Matches { truncated:true, targets, .. } if targets.len() == 64 && targets[0].changed)
        );
        assert_eq!(format!("{answer:?}"), format!("{at:?}"));
    }
    assert_eq!(ids, [0, 1, 0]);
    assert_eq!(page.answers().len(), 2);
}

// What tells two uses of a name apart keeps their lists apart in a response:
// the namespace and the type arguments in C#, `::` and `->` in PHP.
#[test]
fn uses_with_other_candidates_do_not_share_a_list() {
    let one =
        "namespace A { class X { void Get() {} } }\nnamespace C { class Box {} class Box<T> {} }";
    let two =
        "namespace B { class Y { void Get() {} } }\nnamespace D { class Box {} class Box<T> {} }";
    let uses = "namespace A { class U { void F(dynamic a) { a.Get(); Box b; Box<int> c; } } }
namespace B { class V { void F(dynamic a) { a.Get(); a.Get(); } } }";
    let constant = "<?php class X { const Same = 1; }";
    for (end, one, two, uses, lists) in [
        ("cs", one, two, uses, 4),
        (
            "php",
            constant,
            constant,
            "<?php $a->Same; $b::Same; $c::Same;",
            1,
        ),
    ] {
        let mut index = Index::default();
        let path = format!("use.{end}");
        add(&mut index, &format!("one/a.{end}"), one, false);
        add(&mut index, &format!("two/a.{end}"), two, false);
        add(&mut index, &path, uses, false);
        let mut page = Candidates::default();
        for name in index.identifiers(&path, 0) {
            let link = name.preload(&mut page);
            let paged = match &link.answer {
                Answer::Candidates { id } => &page.answers()[*id],
                answer => answer,
            };
            let alone = index.lookup(&path, link.span.line, link.span.columns[0]);
            assert_eq!(
                format!("{paged:?}"),
                format!("{alone:?}"),
                "{:?}",
                link.span
            );
        }
        assert_eq!(page.answers().len(), lists, "{end}");
    }
}

// The uses of a name share one ranking, but the members of a receiver's type
// go first, also when they are beyond the end of the shared list.
#[test]
fn members_of_a_hinted_type_go_ahead_of_the_shared_list() {
    let mut index = Index::default();
    let path = "src/caller.go";
    let caller = "package p\n\nfunc f(a Owner, b Other) {\n\ta.Get()\n\tb.Get()\n\ta.Get()\n}\n";
    add(&mut index, path, caller, false);
    for n in 0..64 {
        let other = "package x\n\ntype Other struct{}\n\nfunc (Other) Get() {}\n";
        add(&mut index, &format!("m/{n:02}/x.go"), other, false);
    }
    // Files with the same content share what was parsed. The shared list ends
    // after the first of them.
    let owner = "package z\n\ntype Owner struct{}\n\nfunc (Owner) Get() {}\n";
    let symbols = Grammar::Go
        .symbols(owner, Instant::now() + Duration::from_secs(1))
        .unwrap();
    let symbols = std::sync::Arc::new(symbols);
    for at in ["z/1/z.go", "z/2/z.go"] {
        index.insert(at.into(), symbols.clone(), false);
    }
    let mut page = Candidates::default();
    let ids: Vec<_> = (index.identifiers(path, 0))
        .map(|id| id.preload(&mut page))
        .filter(|link| link.span.line > 3 && link.span.columns[0] == 4)
        .map(|link| match link.answer {
            Answer::Candidates { id } => id,
            _ => panic!("{link:?}"),
        })
        .collect();
    assert_eq!((ids[0], ids.len()), (ids[2], 3));
    let others = |n| (0..n).map(|n| format!("m/{n:02}/x.go"));
    let owners = ["z/1/z.go", "z/2/z.go"].map(String::from);
    let expected: [Vec<_>; 2] = [
        owners.into_iter().chain(others(62)).collect(),
        others(64).collect(),
    ];
    for (id, expected) in ids.into_iter().zip(expected) {
        let Answer::Matches {
            targets, truncated, ..
        } = &page.answers()[id]
        else {
            panic!()
        };
        assert!(truncated);
        assert_eq!(targets.iter().map(|t| t.path).collect::<Vec<_>>(), expected);
    }
}

// The tempting same-file function named get must not win for x.get().
fn check(path: &str, source: &str, other: &str, dependency: &str) {
    // Every language sees a non-BMP scalar and tab before the uses.
    let prefix = if path.ends_with(".py") {
        "'🍃';\t"
    } else {
        "/*🍃*/\t"
    };
    let marked = source.replace("same();", &format!("{prefix}same();"));
    let source = marked.as_str();
    let mut index = Index::default();
    add(&mut index, path, source, false);
    add(&mut index, other, dependency, true);
    let at = |name| lookup(&index, path, source, name);
    for name in ["local", "same"] {
        let answer = at(name);
        assert!(
            matches!(&answer,Answer::Jump{badge:Badge::Scoped,target} if target.path==path && target.span.line < source.lines().count() as u32),
            "{name} {answer:?}"
        );
    }
    assert!(
        matches!(at("Remote"),Answer::Jump{badge:Badge::Resolved,target} if target.path==other),
        "{:?}",
        at("Remote")
    );
    assert!(
        matches!(
            at("get"),
            Answer::Matches {
                badge: Badge::BestMatches,
                ..
            }
        ),
        "{:?}",
        at("get")
    );
    if path.ends_with(".c") || path.ends_with(".cpp") {
        assert!(matches!(at("External"), Answer::None));
    } else {
        assert!(
            matches!(at("External"), Answer::Outside { line: Some(_), .. }),
            "{path} {:?}",
            at("External")
        );
    }
    let links: Vec<_> = index.links(path).collect();
    assert_eq!(links.len(), index.symbols(path).unwrap().len());
    assert!(
        links
            .iter()
            .any(|link| matches!(link.answer, Answer::Candidates { .. }))
    );
    assert!(links.iter().any(|link| matches!(
        link.answer,
        Answer::Jump {
            badge: Badge::Resolved,
            ..
        }
    )));
}

#[test]
fn rust() {
    check(
        "src/lib.rs",
        "use crate::dep::Remote; use std::io::External;\nfn same(){} fn get(){}\nfn run(x:T){let local=3;\n same(); x.get(); Remote(local); External();}",
        "src/dep.rs",
        "pub fn Remote(x:i32){}",
    )
}
#[test]
fn typescript() {
    check(
        "a.tsx",
        "import {Remote} from './dep';import {External} from 'pkg';\nfunction same(){} function get(){}\nfunction run(x:T){const local=3;\n same(); x.get(); Remote(local); External();}",
        "dep.ts",
        "export function Remote(x:number){}",
    )
}
#[test]
fn javascript() {
    check(
        "a.jsx",
        "import {Remote} from './dep.js';import {External} from 'pkg';\nfunction same(){} function get(){}\nfunction run(x){const local=3;\n same(); x.get(); Remote(local); External();}",
        "dep.js",
        "export function Remote(x){}",
    )
}
#[test]
fn python() {
    check(
        "pkg/a.py",
        "from .dep import Remote\nfrom lib import External\ndef same(): pass\ndef get(): pass\ndef run(x):\n local=3\n same(); x.get(); Remote(local); External()",
        "pkg/dep.py",
        "def Remote(x): pass",
    )
}
#[test]
fn go() {
    check(
        "a.go",
        "package p\nimport d \"dep\"\nimport e \"external\"\nfunc same(){}\nfunc get(){}\nfunc run(x T){local:=3\n same(); x.get(); d.Remote(local); e.External()}",
        "dep/d.go",
        "package dep\nfunc Remote(x int){}",
    )
}
#[test]
fn c() {
    check(
        "a.c",
        "#include \"dep.h\"\n#include <vendor.h>\nvoid same(){} void get(){}\nvoid run(struct T *x){int local=3;\n same(); x->get(); Remote(local); External();}",
        "dep.h",
        "void Remote(int);",
    )
}
#[test]
fn cpp() {
    check(
        "a.cpp",
        "#include \"dep.hpp\"\n#include <vendor>\nvoid same(){} void get(){}\nvoid run(T x){int local=3;\n same(); x.get(); Remote(local); External();}",
        "dep.hpp",
        "void Remote(int);",
    )
}

#[test]
fn cpp_module_lookalikes_are_ordinary_declarations() {
    for (path, source) in [
        ("test.c", "typedef int module;\nmodule value;"),
        ("test.cpp", "struct module {}; \\\nmodule value;"),
        ("test.cpp", "struct module {}; \\\r\nmodule value;"),
        ("test.cpp", "struct module {};\nmodule value = {};"),
        ("test.cpp", "int value;\nimport A;"),
    ] {
        let source = format!("{source}\nauto read() {{ return value; }}");
        let mut index = Index::default();
        add(&mut index, path, &source, false);
        assert!(
            matches!(lookup(&index, path, &source, "value"), Answer::Jump { .. }),
            "{source}"
        );
    }
}

#[test]
fn cpp_only_module_files_suppress_directives() {
    let source = "import A;\nint A(int);\nint run() { return A(); }";
    for path in [
        "test.cpp",
        "test.cc",
        "test.h",
        "test.hpp",
        "test.tcc",
        "test.inl",
        "test.cppm",
    ] {
        let mut index = Index::default();
        add(
            &mut index,
            "A.cppm",
            "export module A; export int A() { return 3; }",
            false,
        );
        add(&mut index, path, source, false);
        let Answer::Matches { targets, .. } = lookup(&index, path, source, "A") else {
            panic!("{path}");
        };
        assert_eq!(targets.len(), 2, "{path}");
        assert_eq!(
            targets.iter().any(|t| t.path == path && t.span.line == 1),
            path != "test.cppm"
        );
    }
    for prefix in [
        "#define module int\nint x;",
        "#define import int\nint x;",
        "int x; struct module {};",
    ] {
        let ty = if prefix.contains("import") {
            "import"
        } else {
            "module"
        };
        for splice in ["", "\\  "] {
            let source = format!("{prefix} int f() {{ {splice}\n{ty} x;\nreturn sizeof(x); }}");
            let mut index = Index::default();
            add(&mut index, "test.cpp", &source, false);
            let local = source.lines().count() as u32 - 1;
            assert!(
                matches!(lookup(&index, "test.cpp", &source, "x"),
                Answer::Jump { target, .. } if target.span.line == local),
                "{source}"
            );
        }
    }
}

#[test]
fn cpp_module_symbols_depend_on_the_path() {
    let mut index = Index::default();
    let source = "import A;\nint f() { return A(); }";
    add(&mut index, "M.cppm", source, false);
    assert!(matches!(
        index.links("M.cppm").last().unwrap().answer,
        Answer::None
    ));
    let other = "int g() { return A(); }";
    add(&mut index, "other.cpp", other, false);
    assert!(matches!(
        lookup(&index, "other.cpp", other, "A"),
        Answer::None
    ));
    add(&mut index, "same.cpp", source, false);
    assert!(
        matches!(lookup(&index, "same.cpp", source, "A"), Answer::Jump { target, .. } if target.span.line == 1)
    );
    assert!(
        matches!(lookup(&index, "other.cpp", other, "A"), Answer::Matches { targets, .. } if targets.len() == 1 && targets[0].path == "same.cpp")
    );
}

#[test]
fn cpp_module_directives_are_outside_ordinary_lookup() {
    let path = "test.cppm";
    let controls = [
        "int module = 1; int import = 3;\nint f(){ module = 2; return ::import + module; }",
        "int import(int x){return x;}\nint module(int x){return x;}\nint f(int x){return module(x) + import(x);}",
        "namespace module { int x; } namespace import { int y; }\nint f(){return module::x + import::y;}",
        "int f(int module,int import){return module + import;}",
        "struct T { int module; int import; };\nint f(T a){return a.module + a.import;}",
        "struct module {}; struct import {};\nmodule *ptr; import *ptr2; bool f(){return ptr==nullptr || ptr2==nullptr;}",
        "struct module {}; module obj; auto get() {return obj;}",
        "struct import {}; import obj; auto get() {return obj;}",
        "#define import(x) ((x)+1)\nint f(){return import(3);}",
        "int M; int N; int A; int part; int Lib; int Sub; int vector; int tag; int X;\nint f(){return M+N+A+part+Lib+Sub+vector+tag+X;}",
        "int f(){return 5;}",
    ];
    for header in [
        "export module M;",
        "export module M.N;",
        "export module M:part;",
        "module;\nexport module M;",
        "export module M;\nmodule :private;",
        "export module M [[vendor::tag]];",
        "[[tag]] import A;",
        "export [[tag]] import A;",
        "export /* head */ module M;",
        "import A [[tag]] [[X]];",
        "module X;",
        "export module M;\nimport A;",
        "export module M;\nimport :part;",
        "export module M;\nexport import :part;",
        "export module M;\nexport import A;",
        "export module M;\nimport Lib.Sub;",
        "export module M;\nimport A [[vendor::tag]];",
        "export module M;\n/* head */ import A;",
        "export module M;\nexport /* head */ import A;",
        "export module M;\nexport \\\nimport A;",
        "export module M;\n\\\nimport A;",
        "export module M;\n#if 1\nimport A;\n#endif",
        "export module M;\nimport \"h.h\";",
        "export module M;\nimport <vector>;",
        "export module M;\nexport import A [[vendor::tag]];",
        "export module M;\nexport import \"h.h\";",
        "export module M;\nexport import <vector>;",
        "export module M;\nexport int value = 1;\nexport int fun() { return value; }",
    ] {
        let end = header
            .lines()
            .take_while(|l| !l.starts_with("export int"))
            .count() as u32;
        for code in controls {
            let source = format!("{header}\n{code}");
            let mut index = Index::default();
            add(&mut index, path, &source, false);
            for link in index.links(path) {
                let span = link.span;
                let refs = index.references(path, span.line, span.columns[0], 0);
                for answer in [link.answer, refs] {
                    let ok = match &answer {
                        Answer::None => true,
                        _ if span.line <= end => false,
                        Answer::Jump { target, .. } => target.span.line > end,
                        Answer::Matches { targets, .. } => {
                            targets.iter().all(|t| t.span.line > end)
                        }
                        _ => true,
                    };
                    assert!(ok, "{source}\n{span:?} {answer:?}");
                }
            }
        }
    }
}

#[test]
fn java_member_lookup_reuses_only_the_same_file_class_and_name() {
    let mut index = Index::default();
    let source = "package p; class Outer { class C {} class D {}
        C first; D second; <C> void f(C local) {}
        class Inner { class C {} C nested; } C again; }";
    for path in ["One.java", "Two.java"] {
        add(
            &mut index,
            path,
            &source.replace("Outer", &path[..3]),
            false,
        );
    }
    let mut page = Candidates::default();
    for path in ["One.java", "Two.java"] {
        for (id, link) in index.identifiers(path, 0).zip(index.links(path)) {
            let s = id.span();
            let answer = index.lookup(path, s.line, s.columns[0]);
            if let Answer::Jump { target, .. } = answer {
                for candidate in [link.answer, id.preload(&mut page).answer] {
                    assert!(matches!(candidate, Answer::Jump { target: t, .. }
                        if t.path == target.path && t.span == target.span));
                }
            }
        }
    }
}

#[test]
fn java() {
    check(
        "A.java",
        "package p; import q.Remote; import vendor.External;\nclass A {void same(){} void get(){}\nvoid run(T x){int local=3;\n same(); x.get(); new Remote(local); new External();}}",
        "pkg/D.java",
        "package q; public class Remote {}",
    )
}
#[test]
fn csharp() {
    check(
        "A.cs",
        "using Q; using External=Lib.Other; namespace P;\nclass A {void same(){} void get(){}\nvoid Run(T x){int local=3;\n same(); x.get(); new Remote(local); new External();}}",
        "unrelated/D.cs",
        "namespace Q; public class Remote {}",
    )
}
#[test]
fn php() {
    check(
        "a.php",
        "<?php namespace P; use Q\\Remote; use Vendor\\External;\nfunction same(){} function get(){}\nfunction run($x){$local=3;\n same(); $x->get(); new Remote($local); new External();}",
        "d.php",
        "<?php namespace Q; class Remote {}",
    )
}

#[test]
fn lexical_shadowing_and_unicode() {
    let mut index = Index::default();
    let path = "lib.rs";
    let source = "fn main(雪:i32){\r\n {let 雪=2;\n let _s=\"🍐\";\tuse_it(雪);}\n use_it(雪);}";
    add(&mut index, path, source, false);
    let column = source.lines().nth(2).unwrap().find('雪').unwrap() - 3 + 1;
    assert!(
        matches!(index.lookup(path,3,column as u32),Answer::Jump{target,..} if target.span.line==2 && target.span.columns==[7,7])
    );
    assert!(matches!(index.lookup(path,4,9),Answer::Jump{target,..} if target.span.line==1));
    assert!(matches!(index.lookup(path, 4, 10), Answer::None));
    assert!(matches!(index.lookup(path, 0, 0), Answer::None));
}

// Each § marks a use. Check the target column too, since a comprehension or
// match arm can put the declaration and all its uses on one line.
fn scoped_uses(path: &str, marked: &str, expected: &[(u32, u32)]) {
    let mut index = Index::default();
    add(&mut index, path, &marked.replace('§', ""), false);
    let mut actual = Vec::new();
    for (row, line) in marked.lines().enumerate() {
        let mut column = 1;
        for part in line.split_inclusive('§') {
            if let Some(prefix) = part.strip_suffix('§') {
                column += prefix.chars().count() as u32;
                let answer = index.lookup(path, row as u32 + 1, column);
                let Answer::Jump {
                    badge: Badge::Scoped,
                    target,
                } = answer
                else {
                    panic!("{line} at {column}: {answer:?}");
                };
                actual.push((target.span.line, target.span.columns[0]));
            }
        }
    }
    assert_eq!(actual, expected, "{marked}");
}

#[test]
fn rust_conditional_bindings() {
    scoped_uses(
        "lib.rs",
        "fn f(n: i32) {
    if let Some(n) = Some(§n + 1) && §n > 0 {
        use_it(§n);
    } else { use_it(§n); }
    while let Some(n) = next(§n) {
        use_it(§n);
    }
    match next(§n) {
        Some(n) if §n > 0 => use_it(§n),
        Some(other) => use_it(§other),
        _ => use_it(§n),
    }
    use_it(§n);
}",
        &[
            (1, 6),
            (2, 17),
            (2, 17),
            (1, 6),
            (1, 6),
            (5, 20),
            (1, 6),
            (9, 14),
            (9, 14),
            (10, 14),
            (1, 6),
            (1, 6),
        ],
    );
}

#[test]
fn rust_guard_bindings_shadow_the_arm_only_after_their_initializer() {
    scoped_uses(
        "lib.rs",
        "fn f(n: i32) {
    match get(n) {
        Some(Pair { item: n, other }) if let Some(n) = get(§n) => use_it(§n, §other),
        _ => use_it(§n),
    }
}",
        &[(3, 27), (3, 51), (3, 30), (1, 6)],
    );
}

#[test]
fn rust_alternative_bindings_are_listed() {
    let mut index = Index::default();
    let src = "fn f(n: i32) { match get() { Ok(n) | Err(n) => use_it(n) } }";
    add(&mut index, "lib.rs", src, false);
    let Answer::Matches {
        badge: Badge::Scoped,
        targets,
        ..
    } = lookup(&index, "lib.rs", src, "n")
    else {
        panic!("expected both pattern bindings");
    };
    assert_eq!(
        targets
            .iter()
            .map(|t| t.span.columns[0])
            .collect::<Vec<_>>(),
        [33, 42]
    );
}

#[test]
fn python_comprehension_bindings() {
    scoped_uses(
        "a.py",
        "def f(x, rows):
    a = [§x for x in §x if §x]
    b = {§x: §x for x in rows}
    c = {§x for x in rows}
    d = (§x for x in rows)
    e = [(§x, §y)
         for x in rows
         for y in §x if §y]
    f = [§x + §y for (x, y) in rows]
    return §x",
        &[
            (2, 16),
            (1, 7),
            (2, 16),
            (3, 19),
            (3, 19),
            (4, 16),
            (5, 16),
            (7, 14),
            (8, 14),
            (7, 14),
            (8, 14),
            (9, 21),
            (9, 24),
            (1, 7),
        ],
    );
}

#[test]
fn python_comprehension_bindings_follow_evaluation_order() {
    scoped_uses(
        "a.py",
        "def f(rows):
    a = [[§x for x in §x] for x in rows]
    b = [§x for x in rows if §x for x in §x]
    c = [§tail for head, *tail in rows]",
        &[(2, 17), (2, 29), (3, 35), (3, 16), (3, 16), (4, 26)],
    );
}

#[test]
fn partial_types_overloads_and_one_name_only() {
    let mut index = Index::default();
    let src = "namespace P; partial class Part {void F(int x){} void F(){} void G(){F();new Part(); Lonely();}}";
    add(&mut index, "a.cs", src, false);
    add(
        &mut index,
        "b.cs",
        "namespace P; partial class Part {}",
        true,
    );
    add(
        &mut index,
        "c.cs",
        "namespace Q; class Other {void Lonely(){}}",
        false,
    );
    for name in ["F", "Part"] {
        assert!(
            matches!(lookup(&index,"a.cs",src,name),Answer::Matches{targets,..} if targets.len()==2)
        )
    }
    assert!(
        matches!(lookup(&index,"a.cs",src,"Lonely"),Answer::Matches{badge:Badge::BestMatches,targets,..} if targets.len()==1)
    )
}
#[test]
fn references_rank_changed_files_and_filter_languages() {
    let mut index = Index::default();
    add(&mut index, "a.py", "def f(): pass\nf()", false);
    add(&mut index, "b.py", "f()", true);
    add(&mut index, "c.go", "package p\nfunc g(){f()}", true);
    let Answer::Matches {
        badge: Badge::Syntactic,
        targets,
        ..
    } = index.references("a.py", 1, 5, 0)
    else {
        panic!()
    };
    assert_eq!(
        targets.iter().map(|t| t.path).collect::<Vec<_>>(),
        ["b.py", "a.py"]
    );
}

#[test]
fn python_where_used_includes_aliases_with_a_competing_submodule() {
    let mut index = Index::default();
    add(
        &mut index,
        "pkg/__init__.py",
        "def x(): pass\ndef y(): pass",
        false,
    );
    let source = "from pkg import x as alias\nr=alias\ndef f():\n    from pkg import y as alias\n    return alias";
    add(&mut index, "one.py", source, false);
    assert!(matches!(index.lookup("one.py", 2, 3), Answer::Jump { .. }));
    add(&mut index, "pkg/x.py", "def run(): pass", false);
    add(&mut index, "pkg/y.py", "def run(): pass", false);
    let Answer::Matches { targets, .. } = index.references("pkg/__init__.py", 1, 5, 0) else {
        panic!()
    };
    let mut sites = targets
        .iter()
        .map(|t| (t.path, t.span.line, t.span.columns[0]))
        .collect::<Vec<_>>();
    sites.sort();
    assert_eq!(
        sites,
        [("one.py", 1, 17), ("one.py", 1, 22), ("one.py", 2, 3)]
    );
}

// Outside JavaScript, an alias counts only in the file that binds it.
#[test]
fn python_where_used_keeps_an_alias_to_its_own_file() {
    let mut index = Index::default();
    add(&mut index, "jobs.py", "def work(): pass", false);
    add(
        &mut index,
        "one.py",
        "from jobs import work as run\nrun()",
        false,
    );
    add(&mut index, "two.py", "from one import run\nrun()", false);
    assert_eq!(
        uses(&index, "jobs.py", "def work(): pass", "work"),
        ["one.py:1:18", "one.py:1:26", "one.py:2:1"]
    );
}

// A use through a package's re-export, even under another name, is a use
// of the declaration, as go to definition says.
#[test]
fn python_where_used_follows_a_package_reexport() {
    let mut index = Index::default();
    add(
        &mut index,
        "shop/models.py",
        "class Model:\n    pass",
        false,
    );
    add(
        &mut index,
        "shop/__init__.py",
        "from .models import Model",
        false,
    );
    let main = "from shop import Model as Renamed\nRenamed()";
    add(&mut index, "main.py", main, false);
    let Answer::Jump { target, .. } = lookup(&index, "main.py", main, "Renamed()") else {
        panic!()
    };
    assert_eq!((target.path, target.span.line), ("shop/models.py", 1));
    let Answer::Matches { targets, .. } = index.references("shop/models.py", 1, 7, 0) else {
        panic!()
    };
    let mut uses = (targets.iter())
        .map(|t| (t.path, t.span.line, t.span.columns[0]))
        .collect::<Vec<_>>();
    uses.sort();
    assert_eq!(
        uses,
        [
            ("main.py", 1, 18),
            ("main.py", 1, 27),
            ("main.py", 2, 1),
            ("shop/__init__.py", 1, 21),
        ]
    );
}

// A submodule the package takes by name before it rebinds that name is not
// a use of the later binding.
#[test]
fn python_where_used_skips_a_submodule_the_package_rebinds() {
    let mut index = Index::default();
    add(
        &mut index,
        "orm/mapper.py",
        "class Mapper:\n    pass",
        false,
    );
    let constructors = "def mapper_fn():\n    pass";
    add(&mut index, "orm/constructors.py", constructors, false);
    let init = "from . import mapper as mapperlib\nfrom .constructors import mapper_fn as mapper";
    add(&mut index, "orm/__init__.py", init, false);
    let Answer::Matches { targets, .. } = index.references("orm/constructors.py", 1, 5, 0) else {
        panic!()
    };
    let uses = (targets.iter())
        .map(|t| (t.path, t.span.line))
        .collect::<Vec<_>>();
    assert!(uses.contains(&("orm/__init__.py", 2)), "{uses:?}");
    assert!(!uses.contains(&("orm/__init__.py", 1)), "{uses:?}");
}

// A module that binds a name twice, as a class and again under a condition,
// gives both as best matches: which one runs is not known.
#[test]
fn python_reexport_bound_twice_is_a_best_matches_list() {
    let mut index = Index::default();
    let backends = "class run:\n    pass\nif FLAG:\n    def run():\n        pass";
    add(&mut index, "pkg/backends.py", backends, false);
    add(
        &mut index,
        "pkg/__init__.py",
        "from .backends import *",
        false,
    );
    let main = "from pkg import run\nrun()";
    add(&mut index, "main.py", main, false);
    let Answer::Matches { badge, targets, .. } = lookup(&index, "main.py", main, "run()") else {
        panic!()
    };
    assert_eq!((badge, targets.len()), (Badge::BestMatches, 2));
}

// A chain too long to follow from one module is still followed from a
// module nearer its end: an answer cut short is not kept for later lookups.
#[test]
fn python_reexport_chain_cut_by_depth_is_not_kept() {
    let mut index = Index::default();
    for i in 0..13 {
        let next = format!("from .m{} import X", i + 1);
        add(&mut index, &format!("pkg/m{i}.py"), &next, false);
    }
    add(&mut index, "pkg/m13.py", "class X:\n    pass", false);
    add(&mut index, "other.py", "class X:\n    pass", false);
    let far = "from pkg.m0 import X\nX()";
    let near = "from pkg.m5 import X\nX()";
    add(&mut index, "far.py", far, false);
    add(&mut index, "near.py", near, false);
    assert!(matches!(
        lookup(&index, "far.py", far, "X()"),
        Answer::Matches { .. }
    ));
    let Answer::Jump { target, .. } = lookup(&index, "near.py", near, "X()") else {
        panic!()
    };
    assert_eq!(target.path, "pkg/m13.py");
}

// A field named in a struct pattern is not a use of the local it is spelled like.
#[test]
fn rust_struct_pattern_field_is_not_a_use_of_a_local() {
    let mut index = Index::default();
    let src = "fn f(expr: E) {\n    let E::U { expr: e } = expr;\n    use_it(expr, e);\n}";
    add(&mut index, "a.rs", src, false);
    let Answer::Matches { targets, .. } = index.references("a.rs", 1, 6, 0) else {
        panic!()
    };
    let lines = targets.iter().map(|t| (t.span.line, t.span.columns[0]));
    assert_eq!(lines.collect::<Vec<_>>(), [(2, 28), (3, 12)]);
}

// Where used for a variable leaves out a label spelled like it, and the reverse.
#[test]
fn a_go_package_name_is_external_only_where_that_is_certain() {
    let mut index = Index::default();
    add(&mut index, "lib/lib.go", "package lib\n", false);
    let skipped = |path, text: &[u8]| UnreadFile::skipped(path, Grammar::Go, Some(text), || false);
    // That it spells the name of another package says nothing about that one.
    let text = b"package gone\nimport \"errors\"\nfunc Open() {}\n";
    index.add_unread(skipped("gone/gone.go", text));
    for (import, badge) in [
        ("errors", Badge::External),
        ("lib", Badge::Resolved),
        // Only a skipped file is in it.
        ("gone", Badge::Resolved),
    ] {
        let source = format!("package app\n\nimport \"{import}\"\n\nvar _ = {import}.Make()\n");
        let path = format!("app/{import}.go");
        add(&mut index, &path, &source, false);
        let Answer::Jump { badge: got, target } = index.lookup(&path, 5, 9) else {
            panic!("{import}: {:?}", index.lookup(&path, 5, 9))
        };
        assert_eq!((got, target.span.line), (badge, 3), "{import}");
    }
    // Before every file is in, or past the size limit, no package is.
    index.incomplete = true;
    let answer = index.lookup("app/errors.go", 5, 9);
    let resolved = |a: &Answer| {
        matches!(
            a,
            Answer::Jump {
                badge: Badge::Resolved,
                ..
            }
        )
    };
    assert!(resolved(&answer), "{answer:?}");
    index.incomplete = false;
    // Named by its package clause, beside an import that lacks a file.
    add(
        &mut index,
        "go-lib/lib.go",
        "package golib\nfunc Make(int) {}\n",
        false,
    );
    let source = "package app\n\nimport (\n\"go-lib\"\n\"gone\"\n)\n\nvar _ = golib.Make(gone.X)\n";
    add(&mut index, "app/two.go", source, false);
    index.add_unread(skipped("gone/more.go", b"package gone\n// golib\n"));
    let answer = index.lookup("app/two.go", 8, 9);
    assert!(
        matches!(&answer, Answer::Jump { target, .. } if target.span.line == 4),
        "{answer:?}"
    );
    // A manifest or a test file says nothing about the name of a package.
    index.add_unread(skipped("gone/go.mod", b""));
    index.add_unread(skipped("gone/cut_test.go", b"<<<<<<< HEAD\npackage gone\n"));
    // What it declares is sure unless the clause of a file of the other package can't be read.
    assert!(!index.unsure_at("app/two.go", 8, 15));
    index.add_unread(skipped("gone/cut.go", b"<<<<<<< HEAD\npackage gone\n"));
    assert!(index.unsure_at("app/two.go", 8, 15));
    // Go builds a download, and a module here declares the path too.
    for (path, text) in [
        (
            "own/go.mod",
            "module ex.org/own\nrequire ex.org/log v1.0.0\n",
        ),
        ("log/go.mod", "module ex.org/log\n"),
    ] {
        index.add_go_manifest(GoManifest::parse(path, text));
    }
    add(&mut index, "log/log.go", "package log\n", false);
    let source = "package own\n\nimport \"ex.org/log\"\n\nvar _ = log.Make()\n";
    add(&mut index, "own/own.go", source, false);
    let answer = index.lookup("own/own.go", 5, 9);
    assert!(resolved(&answer), "{answer:?}");
    // Go refuses two imports of one name, so neither is sure.
    let source = "package app\n\nimport (\n\"a/tar\"\n\"b/tar\"\n)\n\nvar _ = tar.New()\n";
    add(&mut index, "app/both.go", source, false);
    let answer = index.lookup("app/both.go", 8, 9);
    let Answer::Matches { targets, .. } = &answer else {
        panic!("{answer:?}")
    };
    let lines = targets.iter().map(|t| t.span.line).collect::<Vec<_>>();
    assert_eq!(lines, [4, 5]);
    // The clause of a vendored file can be unread too. No `modules.txt` says
    // that the package is there.
    let source = "package app\n\nimport \"ex.org/foo\"\n\nvar _ = foo.Run()\n";
    add(&mut index, "app/foo.go", source, false);
    assert!(!index.unsure_at("app/foo.go", 5, 13));
    index.add_unread(skipped("vendor/ex.org/foo/foo.go", b"<<<<<<< HEAD\n"));
    assert!(index.unsure_at("app/foo.go", 5, 13));
    // A file whose text was not read is in its directory too.
    let source = "package app\n\nimport \"shut\"\n\nvar _ = shut.Make()\n";
    add(&mut index, "app/shut.go", source, false);
    let unread = UnreadFile::skipped("shut/shut.go", Grammar::Go, None, || false);
    index.add_unread(unread);
    let answer = index.lookup("app/shut.go", 5, 9);
    assert!(resolved(&answer), "{answer:?}");
    // It can declare any name there.
    let source = "package shut\n\nfunc Make() {}\nvar _ = Make()\n";
    add(&mut index, "shut/make.go", source, false);
    assert!(index.unsure_at("shut/make.go", 4, 9));
}

// A file read with replaced bytes is in the index, all but the names on their lines.
#[test]
fn a_replaced_line_of_a_go_file_can_declare_a_name() {
    let mut index = Index::default();
    let source = "package a\n\nfunc Sum() {}\nfunc Cap() {}\nfunc Größe() {}\nvar _, _, _ = Sum(), Cap(), Größe()\n";
    add(&mut index, "a/a.go", source, false);
    let user = "package b\n\nimport \"a\"\n\nvar _ = a.Cap()\n";
    add(&mut index, "b/b.go", user, false);
    let bytes = b"package a\n\n// Sum\xe9 \nfunc use() { Cap() }\n";
    let text = String::from_utf8_lossy(bytes);
    let deadline = Instant::now() + Duration::from_secs(5);
    let symbols = Grammar::Go.symbols(&text, deadline).unwrap();
    index.add_unread(UnreadFile::replaced("a/b.go", &symbols, bytes, || false));
    // One beyond ASCII can be spelled with the bytes that were replaced.
    for name in ["Sum", "Größe"] {
        let answer = lookup(&index, "a/a.go", source, name);
        assert!(matches!(answer, Answer::Matches { .. }), "{answer:?}");
    }
    let answer = lookup(&index, "a/a.go", source, "Cap");
    assert!(matches!(answer, Answer::Jump { .. }), "{answer:?}");
    // The name of its package is known.
    assert!(!index.unsure_at("b/b.go", 5, 11));
}

#[test]
fn references_of_a_go_value_include_one_read_as_a_type_and_no_type() {
    let mut index = Index::default();
    let types = "package k8s\n\ntype Pod struct{}\ntype Max int\ntype Any int\n";
    add(&mut index, "k8s/types.go", types, false);
    let build = "package build\n\nimport \"k8s\"\n\n\
        func Pod() *k8s.Pod { return nil }\nconst Max = 1\nvar Any = 2\n";
    add(&mut index, "build/build.go", build, false);
    let app = "package app\n\nimport (\n\"build\"\n\"k8s\"\n)\n\n\
        var a, b, c = new(k8s.Pod), new(k8s.Max), new(k8s.Any)\n\
        var d, e, f = new(build.Pod), new(build.Max), new(build.Any)\n";
    add(&mut index, "app/app.go", app, false);
    for (line, column) in [(5, 6), (6, 7), (7, 5)] {
        let Answer::Matches { targets, .. } = index.references("build/build.go", line, column, 0)
        else {
            panic!()
        };
        // Not the types of that name in the other package.
        let uses: Vec<_> = targets.iter().map(|t| (t.path, t.span.line)).collect();
        assert_eq!(uses, [("app/app.go", 9)], "{line}");
    }
}

// Going back over every block of generated code would take time that grows with its square.
#[test]
fn a_go_assignment_is_looked_for_among_the_last_thousand_declarations() {
    for (blocks, found) in [(990, true), (1010, false)] {
        let blocks = "{ err := g(); h(err) }\n".repeat(blocks);
        let source = format!("package a\nfunc f() {{\nerr := g()\n{blocks}a, err := g()\n}}\n");
        let mut index = Index::default();
        add(&mut index, "a.go", &source, false);
        let answer = lookup(&index, "a.go", &source, "err");
        let jump = matches!(&answer, Answer::Jump { target, .. } if target.span.line == 3);
        assert_eq!(jump, found, "{answer:?}");
    }
}

#[test]
fn references_of_a_go_package_name_stay_with_its_import() {
    let source = "package shop\n\nimport tar \"ex.org/shop/archive\"\n\n\
        func open() { tar.Open(); tar.Open() }\n\
        func hide(tar *box) { tar.Open() }\n\
        type box struct{ tar int }\n";
    let mut index = Index::default();
    add(&mut index, "shop/a.go", source, false);
    let other = "package shop\n\nimport \"archive/tar\"\n\nvar _ = tar.New()\n";
    add(&mut index, "shop/b.go", other, true);
    let uses = |path, line, column| {
        let Answer::Matches { targets, .. } = index.references(path, line, column, 0) else {
            panic!()
        };
        (targets.iter())
            .map(|t| (t.path, t.span.line, t.span.columns[0]))
            .collect::<Vec<_>>()
    };
    let all = [3, 5, 5].into_iter().zip([8, 15, 27]);
    let all: Vec<_> = all.map(|(l, c)| ("shop/a.go", l, c)).collect();
    assert_eq!(uses("shop/a.go", 5, 15), all);
    assert_eq!(uses("shop/a.go", 3, 8), all);
    assert_eq!(uses("shop/b.go", 5, 9), [("shop/b.go", 5, 9)]);
    // A name from the package is still looked for everywhere.
    assert!(uses("shop/a.go", 5, 19).len() > 2);
}

#[test]
fn references_of_a_go_variable_include_what_only_assigns_to_it() {
    let src = "package a\nfunc f() error {\n\ta, err := g()\n\tc, err := g()\n\t_, _ = a, c\n\treturn err\n}\n";
    let mut index = Index::default();
    add(&mut index, "a.go", src, false);
    // From the declaration, the second `:=` and the use after it alike.
    for (line, column) in [(3, 5), (4, 5), (6, 9)] {
        let Answer::Matches { targets, .. } = index.references("a.go", line, column, 0) else {
            panic!()
        };
        let lines: Vec<_> = targets.iter().map(|t| t.span.line).collect();
        assert_eq!(lines, [4, 6], "{line}");
    }
}

#[test]
fn references_keep_labels_and_variables_apart() {
    for (path, src, variable, label) in [
        (
            "a.rs",
            "fn f() {\n    let outer = 1;\n    'outer: loop { break 'outer; }\n    read(outer);\n}",
            (2, 9),
            (3, 6),
        ),
        (
            "a.js",
            "function f() {\n    let outer = 1;\n    outer: for (;;) { break outer; }\n    read(outer);\n}",
            (2, 9),
            (3, 5),
        ),
        (
            "A.java",
            "class A { void f() {\n    int outer = 1;\n    outer: for (;;) { break outer; }\n    read(outer);\n} }",
            (2, 9),
            (3, 5),
        ),
        (
            "a.go",
            "package p; func f() {\n    outer := 1\nouter: for { break outer }\n    read(outer)\n}",
            (2, 5),
            (3, 1),
        ),
    ] {
        let mut index = Index::default();
        add(&mut index, path, src, false);
        for ((line, column), expected) in [(variable, 4), (label, 3)] {
            let Answer::Matches { targets, .. } = index.references(path, line, column, 0) else {
                panic!("{path}")
            };
            assert!(!targets.is_empty(), "{path}");
            assert!(targets.iter().all(|t| t.span.line == expected), "{path}");
        }
    }
}

// Under `#if`, `case Index key:` reads as a declaration and a label. The name
// is not a label, so Where used still finds both of its places.
#[test]
fn references_reach_a_case_pattern_misread_as_a_label() {
    let src = "class A { int F(object o) {\n    switch (o) {\n    case int i:\n        return i;\n#if X\n    case Index key:\n        return key.Value;\n#endif\n    }\n    return 0;\n} }";
    let mut index = Index::default();
    add(&mut index, "A.cs", src, false);
    for (line, column) in [(6, 16), (7, 16)] {
        let Answer::Matches { targets, .. } = index.references("A.cs", line, column, 0) else {
            panic!()
        };
        let lines = targets.iter().map(|t| t.span.line).collect::<Vec<_>>();
        assert_eq!(lines, [6, 7], "{line}:{column}");
    }
}

#[test]
fn aliases_resolve_in_their_own_modules() {
    for (path, source, other, dependency) in [
        (
            "src/a.rs",
            "use crate::dep::Work as Alias; fn run(){Alias();}",
            "src/dep.rs",
            "pub fn Work(){}",
        ),
        (
            "dir/app.ts",
            "import {Work as Alias} from '../dep'; Alias()",
            "dep.ts",
            "export function Work(){}",
        ),
        (
            "pkg/app.py",
            "from .dep import Work as Alias\nAlias()",
            "pkg/dep.py",
            "def Work(): pass",
        ),
        (
            "app.cs",
            "using Alias = Other.Work; namespace P; class App { void Run(){new Alias();} }",
            "any.cs",
            "namespace Other {public class Work {}}",
        ),
        (
            "app.php",
            "<?php namespace P; use Other\\Work as Alias; new Alias();",
            "any.php",
            "<?php namespace Other; class Work {}",
        ),
    ] {
        let mut index = Index::default();
        add(&mut index, path, source, false);
        add(&mut index, other, dependency, false);
        let result = lookup(&index, path, source, "Alias");
        assert!(
            matches!(&result,Answer::Jump{target,..} if target.path==other),
            "{path}: {result:?}"
        );
    }
}

fn java_bills() -> Index {
    let mut index = Index::default();
    for package in ["report", "prices", "other"] {
        add(
            &mut index,
            &format!("{package}/Bill.java"),
            &format!("package {package}; public class Bill {{ public void Bill() {{}} }}"),
            false,
        );
    }
    index
}

#[test]
fn java_single_type_import_precedes_siblings_and_wildcards() {
    let path = "report/Printer.java";
    let mut index = java_bills();
    let src =
        "package report; import prices.Bill; import other.*; import static java.lang.Math.abs;
        class Printer { void print(Bill b, report.Bill local) { b.Bill(); abs(5); } }";
    add(&mut index, path, src, false);
    let result = lookup(&index, path, src, "Bill b");
    assert!(
        matches!(&result, Answer::Jump { badge: Badge::Resolved, target }
        if target.path == "prices/Bill.java"),
        "{result:?}"
    );
    assert!(!matches!(
        lookup(&index, path, src, "Bill()"),
        Answer::Jump { .. }
    ));
    // A qualified name names its own package's type, never the import's.
    assert!(matches!(lookup(&index, path, src, "Bill local"),
        Answer::Jump { target, .. } if target.path == "report/Bill.java"));
    assert!(matches!(
        lookup(&index, path, src, "abs("),
        Answer::Outside { .. }
    ));
    for (p, import) in [("Wildcard.java", "import prices.*;"), ("Sibling.java", "")] {
        let src = format!("package report; {import} class A {{ Bill b; }}");
        add(&mut index, p, &src, false);
        assert!(matches!(lookup(&index, p, &src, "Bill"),
            Answer::Jump { target, .. } if target.path == "report/Bill.java"));
    }
    index.incomplete = true;
    assert!(matches!(
        lookup(&index, path, src, "Bill b"),
        Answer::Matches {
            badge: Badge::BestMatches,
            ..
        }
    ));
}

#[test]
fn php_class_use_and_alias_precede_namespace_siblings() {
    for (import, expected, line) in [
        (r"use Pricing\Bill;", "Pricing/types.php", 2),
        (r"use Pricing\Invoice as Bill;", "Pricing/types.php", 3),
        (r"use Pricing\{Invoice as BILL};", "Pricing/types.php", 3),
        (r"use Pricing\Bill as Invoice;", "Reports/Bill.php", 1),
        (
            r"use function Pricing\invoice as Bill;",
            "Reports/Bill.php",
            1,
        ),
        (r"use const Pricing\Bill;", "Reports/Bill.php", 1),
        ("", "Reports/Bill.php", 1),
    ] {
        let path = "Reports/print.php";
        let src = format!("<?php namespace Reports; {import} function report(Bill $b) {{}}");
        let mut index = Index::default();
        add(&mut index, path, &src, false);
        add(
            &mut index,
            "Reports/Bill.php",
            "<?php namespace Reports; class Bill {}",
            false,
        );
        add(
            &mut index,
            "Pricing/types.php",
            "<?php namespace Pricing;\nclass Bill {}\nclass Invoice {}",
            false,
        );
        let result = lookup(&index, path, &src, "Bill");
        assert!(
            matches!(&result, Answer::Jump { badge: Badge::Resolved, target }
            if target.path == expected && target.span.line == line),
            "{import} {result:?}"
        );
    }
}

// Where used for a member lists the uses that reach it through a static import.
#[test]
fn java_static_import_uses_are_listed_under_the_member() {
    let mut index = Index::default();
    let lib = "package util;\npublic class Strings {\n    public static String trim(String s) { return s; }\n}";
    add(&mut index, "util/Strings.java", lib, false);
    let app = "package app;\nimport static util.Strings.trim;\nclass A {\n    String f() { return trim(\"\"); }\n}";
    add(&mut index, "app/A.java", app, false);
    assert!(matches!(lookup(&index, "app/A.java", app, "trim("),
        Answer::Jump { target, .. } if target.path == "util/Strings.java"));
    let Answer::Matches { targets, .. } = index.references("util/Strings.java", 3, 26, 0) else {
        panic!()
    };
    let mut sites = targets
        .iter()
        .map(|t| (t.path, t.span.line))
        .collect::<Vec<_>>();
    sites.sort();
    assert_eq!(sites, [("app/A.java", 2), ("app/A.java", 4)]);
}

#[test]
fn explicit_type_imports_do_not_guess_when_missing_or_ambiguous() {
    let mut index = java_bills();
    for (path, imports) in [
        ("Missing.java", "import missing.Bill; import prices.*;"),
        ("Partial.java", "import prices.Bill; import missing.Bill;"),
        ("Conflict.java", "import prices.Bill; import other.Bill;"),
    ] {
        let src = format!("package report; {imports} class Printer {{ Bill b; }}");
        add(&mut index, path, &src, false);
        let result = lookup(&index, path, &src, "Bill");
        assert!(
            matches!(result, Answer::Matches { .. } | Answer::Outside { .. }),
            "{imports} {result:?}"
        );
    }
    let src =
        r"<?php namespace Reports; use Vendor\Invoice as Bill; function printBill(Bill $b) {}";
    add(
        &mut index,
        "Bill.php",
        "<?php namespace Reports; class Bill {}",
        false,
    );
    add(&mut index, "print.php", src, false);
    assert!(matches!(
        lookup(&index, "print.php", src, "Bill $b"),
        Answer::Outside { .. }
    ));
}

// A struct and its typedef of the same name, and a prototype beside its
// definition, are one declaration: Where used from any of them, or from a
// use, lists the same uses.
#[test]
fn c_references_of_one_declaration_declared_twice() {
    let header = "typedef struct Foo {\n    int x;\n} Foo;\nint work(void);\n";
    let source = "#include \"a.h\"\nFoo f;\nstruct Foo *p;\nint work(void) { return f.x; }\nint run(void) { return work(); }\n";
    let mut index = Index::default();
    add(&mut index, "a.h", header, false);
    add(&mut index, "a.c", source, false);
    let places = |path, line, column| match index.references(path, line, column, 0) {
        Answer::Matches { targets, .. } => {
            let mut places = targets
                .iter()
                .map(|t| (t.path.to_string(), t.span.line, t.span.columns[0]))
                .collect::<Vec<_>>();
            places.sort();
            places
        }
        _ => panic!("{path}:{line}:{column}"),
    };
    let foo = [("a.c", 2, 1), ("a.c", 3, 8)].map(|(p, l, c)| (p.to_string(), l, c));
    for (path, line, column) in [("a.h", 1, 16), ("a.h", 3, 3), ("a.c", 2, 1), ("a.c", 3, 8)] {
        assert_eq!(places(path, line, column), foo, "{path}:{line}:{column}");
    }
    let work = [("a.c".to_string(), 5, 24)];
    for (path, line, column) in [("a.h", 4, 5), ("a.c", 4, 5), ("a.c", 5, 24)] {
        assert_eq!(places(path, line, column), work, "{path}:{line}:{column}");
    }
}

// Where used for a C enum constant, from its declaration or from a use in a
// file that includes it, lists the same uses, a case label among them.
#[test]
fn c_references_of_an_enum_constant() {
    let header = "enum Color { RED, GREEN };\n";
    let source = "#include \"a.h\"\nint f(enum Color c) {\n    switch (c) {\n    case RED: return 1;\n    }\n    return RED;\n}\n";
    let mut index = Index::default();
    add(&mut index, "a.h", header, false);
    add(&mut index, "a.c", source, false);
    let places = |path, line, column| match index.references(path, line, column, 0) {
        Answer::Matches { targets, .. } => {
            let mut places = (targets.iter())
                .map(|t| (t.path.to_string(), t.span.line, t.span.columns[0]))
                .collect::<Vec<_>>();
            places.sort();
            places
        }
        _ => panic!("{path}:{line}:{column}"),
    };
    let red = [("a.c".to_string(), 4, 10), ("a.c".to_string(), 6, 12)];
    for (path, line, column) in [("a.h", 1, 14), ("a.c", 4, 10), ("a.c", 6, 12)] {
        assert_eq!(places(path, line, column), red, "{path}:{line}:{column}");
        assert!(
            matches!(index.lookup(path, line, column), Answer::Jump { target, .. } if target.path == "a.h"),
            "{path}:{line}:{column}"
        );
    }
}

// Where used for a TypeScript namespace member or enum member lists the same
// uses from its declaration and from a use, in whichever order the files
// arrive and the questions come.
#[test]
fn typescript_references_of_namespace_and_enum_members() {
    let n = "export namespace N { export const x = 1; }\nexport enum Color { Red }\n";
    let main = "import { N, Color } from \"./n\";\nN.x;\nColor.Red;\nlet r = Color.Red;\n";
    for order in [["n.ts", "main.ts"], ["main.ts", "n.ts"]] {
        let mut index = Index::default();
        for path in order {
            add(
                &mut index,
                path,
                if path == "n.ts" { n } else { main },
                false,
            );
        }
        for round in 0..2 {
            let places = |path, line, column| match index.references(path, line, column, 0) {
                Answer::Matches { targets, .. } => {
                    let mut places = (targets.iter())
                        .map(|t| (t.path.to_string(), t.span.line, t.span.columns[0]))
                        .collect::<Vec<_>>();
                    places.sort();
                    places
                }
                _ => panic!("{path}:{line}:{column}"),
            };
            let x = [("main.ts".to_string(), 2, 3)];
            let red = [
                ("main.ts".to_string(), 3, 7),
                ("main.ts".to_string(), 4, 15),
            ];
            let mut asked = [
                ("n.ts", 1, 35, &x[..]),
                ("main.ts", 2, 3, &x[..]),
                ("n.ts", 2, 21, &red[..]),
                ("main.ts", 3, 7, &red[..]),
                ("main.ts", 4, 15, &red[..]),
            ];
            if round == 1 {
                asked.reverse();
            }
            for (path, line, column, uses) in asked {
                let at = format!("{order:?} {round} {path}:{line}:{column}");
                assert_eq!(places(path, line, column), uses, "{at}");
                assert!(
                    path == "n.ts"
                        || matches!(index.lookup(path, line, column), Answer::Jump { target, .. } if target.path == "n.ts"),
                    "{at}"
                );
            }
        }
    }
}

// Where used for what a namespace keeps to itself stays in its block.
#[test]
fn typescript_references_of_namespace_locals() {
    let n = "export namespace N {\n  const h = 1;\n  export function f() { const v = h; return v; }\n}\n";
    let other = "const h = 2;\nconst v = h;\nexport { v };\n";
    let mut index = Index::default();
    add(&mut index, "n.ts", n, false);
    add(&mut index, "other.ts", other, false);
    for (line, column, uses) in [(2, 9, (3, 35)), (3, 31, (3, 45))] {
        let Answer::Matches { targets, .. } = index.references("n.ts", line, column, 0) else {
            panic!("{line}:{column}");
        };
        let places = (targets.iter())
            .map(|t| (t.path, t.span.line, t.span.columns[0]))
            .collect::<Vec<_>>();
        assert_eq!(places, [("n.ts", uses.0, uses.1)], "{line}:{column}");
    }
}

// An enum member is named only through its enum, so a bare name's list
// leaves it out.
#[test]
fn typescript_bare_name_lists_leave_out_enum_members() {
    let mut index = Index::default();
    add(&mut index, "a.ts", "export const CONTEXT = 1;\n", false);
    add(
        &mut index,
        "b.ts",
        "export const CONTEXT = 2;\nexport enum P { CONTEXT }\n",
        false,
    );
    let main = "use(CONTEXT);\n";
    add(&mut index, "main.ts", main, false);
    let Answer::Matches { targets, .. } = lookup(&index, "main.ts", main, "CONTEXT") else {
        panic!("{:?}", lookup(&index, "main.ts", main, "CONTEXT"));
    };
    let mut places = (targets.iter())
        .map(|t| (t.path, t.span.line))
        .collect::<Vec<_>>();
    places.sort();
    assert_eq!(places, [("a.ts", 1), ("b.ts", 1)]);
}

// An incomplete index leaves a namespace's members in the same file certain,
// and an imported one's a list.
#[test]
fn typescript_namespace_members_in_an_incomplete_index() {
    let mut index = Index::default();
    let n = "export namespace N { export const x = 1; }\nN.x;\n";
    add(&mut index, "n.ts", n, false);
    let main = "import { N } from \"./n\";\nN.x;\n";
    add(&mut index, "main.ts", main, false);
    index.incomplete = true;
    assert!(matches!(index.lookup("n.ts", 2, 3), Answer::Jump { .. }));
    assert!(matches!(
        index.lookup("main.ts", 2, 3),
        Answer::Matches { .. }
    ));
}

#[test]
fn conditional_definitions_are_never_tiebroken_by_position() {
    let src = "#ifdef A\nvoid work(){}\n#else\nvoid work(){}\n#endif\nvoid run(){work();}";
    let mut index = Index::default();
    add(&mut index, "app.c", src, false);
    assert!(
        matches!(lookup(&index,"app.c",src,"work"),Answer::Matches{targets,..} if targets.len()==2)
    );
}

#[test]
fn an_import_in_a_different_scope_cannot_capture_a_name() {
    let src = "def first():\n from .dep import work\n work()\ndef second():\n work()";
    let mut index = Index::default();
    add(&mut index, "a.py", src, false);
    add(&mut index, "dep.py", "def work(): pass", false);
    assert!(matches!(index.lookup("a.py", 3, 2), Answer::Jump { .. }));
    assert!(matches!(
        index.lookup("a.py", 5, 2),
        Answer::Matches {
            badge: Badge::BestMatches,
            ..
        }
    ));
}

#[test]
fn go_package_and_external_import_with_the_same_directory_suffix() {
    let src = "package p\nimport x \"example.org/other/lib\"\nfunc run(){Work(); x.Find()}";
    let mut index = Index::default();
    index.set_go_module("example.org/project");
    add(&mut index, "a.go", src, false);
    add(&mut index, "b.go", "package p\nfunc Work(){}", false);
    add(
        &mut index,
        "lib/lib.go",
        "package lib\nfunc Find(){}",
        false,
    );
    assert!(
        matches!(lookup(&index,"a.go",src,"Work"),Answer::Jump{target,..} if target.path=="b.go")
    );
    assert!(matches!(
        lookup(&index, "a.go", src, "Find"),
        Answer::Outside { line: Some(2), .. }
    ));
}

#[test]
fn member_hints_rank_and_self_access_uses_the_owner() {
    let src = "class A:\n def get(self): pass\n def run(self): return self.get()\nclass B:\n def get(self): pass\ndef run(b: B): return b.get()";
    let mut index = Index::default();
    add(&mut index, "app.py", src, false);
    assert!(matches!(index.lookup("app.py",3,30),Answer::Jump{target,..} if target.span.line==2));
    assert!(
        matches!(lookup(&index,"app.py",src,"get"),Answer::Matches{targets,..} if targets[0].span.line==5)
    );
}

#[test]
fn incomplete_indices_do_not_assert_a_unique_import() {
    let src = "from .dep import work\nwork()";
    let mut index = Index::default();
    index.incomplete = true;
    add(&mut index, "app.py", src, false);
    add(&mut index, "dep.py", "def work():pass", false);
    assert!(matches!(
        lookup(&index, "app.py", src, "work"),
        Answer::Matches {
            badge: Badge::BestMatches,
            ..
        }
    ));
}

#[test]
fn incomplete_indices_list_a_go_key_field() {
    let src = "package app\nvar s = Server{addr: \"x\"}";
    for incomplete in [false, true] {
        let mut index = Index::default();
        index.incomplete = incomplete;
        add(&mut index, "a.go", src, false);
        add(
            &mut index,
            "b.go",
            "package app\ntype Server struct{ addr string }",
            false,
        );
        let answer = lookup(&index, "a.go", src, "addr");
        assert_eq!(
            matches!(
                answer,
                Answer::Matches {
                    badge: Badge::BestMatches,
                    ..
                }
            ),
            incomplete
        );
    }
}

#[test]
fn incomplete_indices_list_a_cpp_namespace_member() {
    // A skipped file can declare the name a second time.
    let src = "#include \"b.hpp\"\nnamespace n { int f() { return helper(); } }";
    for incomplete in [false, true] {
        let mut index = Index::default();
        index.incomplete = incomplete;
        add(&mut index, "a.cpp", src, false);
        add(&mut index, "b.hpp", "namespace n { int helper(); }", false);
        let answer = lookup(&index, "a.cpp", src, "helper");
        assert_eq!(
            matches!(answer, Answer::Jump { .. }),
            !incomplete,
            "{answer:?}"
        );
    }
}

#[test]
fn incomplete_indices_list_a_csharp_member_over_a_primary_constructor_parameter() {
    // The other part's member is looked up through the type, the parameter
    // is file-local.
    let src = "partial class S(int n, int m) {\n  int A() => n + m;\n}";
    for incomplete in [false, true] {
        let mut index = Index::default();
        index.incomplete = incomplete;
        add(&mut index, "a.cs", src, false);
        add(&mut index, "b.cs", "partial class S { int n; }", false);
        let member = lookup(&index, "a.cs", src, "n + m");
        if incomplete {
            assert!(matches!(
                member,
                Answer::Matches {
                    badge: Badge::BestMatches,
                    ..
                }
            ));
        } else {
            assert!(matches!(member, Answer::Jump { target, .. } if target.path == "b.cs"));
        }
        assert!(matches!(
            lookup(&index, "a.cs", src, "m;"),
            Answer::Jump { badge: Badge::Scoped, target, .. } if target.span.line == 1
        ));
    }
}

#[test]
fn where_used_of_a_primary_constructor_parameter_skips_uses_a_member_hides() {
    let src = "class S(int log) : B(log) {\n  int log = log;\n  int Get() => log;\n}";
    let mut index = Index::default();
    add(&mut index, "a.cs", src, false);
    let lines = |line, column| match index.references("a.cs", line, column, 0) {
        Answer::Matches { targets, .. } => targets
            .iter()
            .map(|t| (t.span.line, t.span.columns[0]))
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    // The member body's use is the field's.
    assert_eq!(lines(1, 13), [(1, 22), (2, 13)]);
    // In a derived type the body's use is a list that holds the parameter.
    let src = "class B { protected int log; }\nclass D(int log) : B {\n  int Get() => log;\n}";
    let mut index = Index::default();
    add(&mut index, "b.cs", src, false);
    assert!(matches!(
        index.references("b.cs", 2, 13, 0),
        Answer::Matches { targets, .. } if targets.iter().any(|t| t.span.line == 3)
    ));
    // Another part of a partial type, but not another type, and a type-named
    // qualifier, which may read an instance member.
    let mut index = Index::default();
    let a = "namespace App;\npartial class Tray(int seconds) {}\nrecord V(Dev Dev) : W(Dev.Lat);";
    add(&mut index, "a.cs", a, false);
    let b = "namespace App;\npartial class Tray {\n  int B() => seconds;\n}\nclass O { int D() => seconds; }";
    add(&mut index, "b.cs", b, false);
    let uses = |line, column| match index.references("a.cs", line, column, 0) {
        Answer::Matches { targets, .. } => targets
            .iter()
            .map(|t| (t.path, t.span.line))
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(uses(2, 24), [("b.cs", 3)]);
    assert_eq!(uses(3, 14), [("a.cs", 3)]);
    // A type-named qualifier is the parameter's where go-to answers with it:
    // before an instance member, not before a constant. The type's uses keep
    // every spelling.
    let src = "class Dev { public int Lat; public const int Size = 1; }\nrecord V(Dev Dev) : W(Dev.Lat) { int S() => Dev.Size; }";
    let mut index = Index::default();
    add(&mut index, "f.cs", src, false);
    let columns = |line, column| match index.references("f.cs", line, column, 0) {
        Answer::Matches { targets, .. } => targets
            .iter()
            .map(|t| (t.span.line, t.span.columns[0]))
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(columns(2, 14), [(2, 23)]);
    assert!(columns(1, 7).contains(&(2, 45)));
    // In another part, a field, a method's parameter, a local and a lambda's
    // parameter claim their names. A namesake type that is not partial is not
    // a part.
    let a = "namespace N;\npartial class C(int x, int shadow, int lam, int fld) { int y = x + shadow + lam + fld; }";
    let b = "namespace N;\npartial class C {\n  int fld = 3;\n  void M(int shadow) { Use(shadow); }\n  void N() { int x = 1; Use(x); }\n  System.Func<int, int> L = lam => lam + 1;\n  int F() => fld + x;\n}";
    let e = "namespace N;\nclass C { int G() => x; }";
    for (other, src, x) in [("d.cs", b, Some(7)), ("e.cs", e, None)] {
        let mut index = Index::default();
        add(&mut index, "c.cs", a, false);
        add(&mut index, other, src, false);
        let uses = |column| match index.references("c.cs", 2, column, 0) {
            Answer::Matches { targets, .. } => targets
                .iter()
                .map(|t| (t.path, t.span.line))
                .collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        let expected: Vec<_> = [("c.cs", 2)]
            .into_iter()
            .chain(x.map(|l| (other, l)))
            .collect();
        assert_eq!(uses(21), expected);
        for column in [28, 40, 49] {
            assert_eq!(uses(column), [("c.cs", 2)], "{column}");
        }
    }
}

#[test]
fn no_lexical_jump_through_a_macro_member_or_a_shadowed_module() {
    for (path, src) in [
        ("main.rs", "fn get(){} fn f(){check!(x.get());}"),
        ("a.js", "const x = require('./api'); function f(x){x.get()}"),
    ] {
        let mut index = Index::default();
        add(&mut index, path, src, false);
        add(&mut index, "api.js", "export function get(){}", false);
        assert!(
            !matches!(lookup(&index, path, src, "get"), Answer::Jump { .. }),
            "{path}"
        );
    }
}

#[test]
fn references_do_not_escape_local_scope_and_can_be_paged() {
    let mut index = Index::default();
    let src = format!(
        "fn f(value:i32){{{}}} fn g(value:i32){{read(value);}}",
        "read(value);".repeat(67)
    );
    add(&mut index, "a.rs", &src, false);
    assert!(
        matches!(index.references("a.rs",1,6,0),Answer::Matches{targets,truncated:true,..} if targets.len()==64)
    );
    assert!(
        matches!(index.references("a.rs",1,6,64),Answer::Matches{targets,truncated:false,..} if targets.len()==3)
    );
}

// A call is never a use of a Java type parameter of the same name.
// A type named by a C++ constrained template parameter is a use of it.
#[test]
fn cpp_constrained_template_parameter_references() {
    let mut index = Index::default();
    let src = "template <class X> concept C = true;
struct T {};
template <C T> void f(T t) { T u = t; ns::T<1> v; }
void g(T t) {}";
    add(&mut index, "a.cpp", src, false);
    let Answer::Matches { targets, .. } = index.references("a.cpp", 3, 13, 0) else {
        panic!("no references");
    };
    let sites: Vec<_> = targets
        .iter()
        .map(|t| (t.span.line, t.span.columns[0]))
        .collect();
    assert_eq!(sites, [(3, 23), (3, 30)]);
}

#[test]
fn cpp_namespace_member_references_keep_misread_uses() {
    // Where used from a namespace member's own name still lists the uses the
    // parser misreads after an unexpanded macro, as `const Options&` in leveldb.
    let mut index = Index::default();
    let src = "#define EXPORT
namespace n { struct EXPORT Opt {}; void use(const Opt&); Opt make(); }";
    add(&mut index, "a.cpp", src, false);
    let Answer::Matches { targets, .. } = index.references("a.cpp", 2, 29, 0) else {
        panic!("no references");
    };
    let sites: Vec<_> = targets
        .iter()
        .map(|t| (t.span.line, t.span.columns[0]))
        .collect();
    assert_eq!(sites, [(2, 52), (2, 59)]);
}

#[test]
fn cpp_namespace_member_references_are_the_same_from_every_use() {
    // A use that jumps to a namespace member lists the uses its declaration
    // lists, including one the parser reads as a type.
    let mut index = Index::default();
    let header = "namespace n { template <class T> constexpr bool flag_v = true; }";
    add(&mut index, "w.hpp", header, false);
    let src = "#include \"w.hpp\"
bool a = n::flag_v<int>;
static_assert(std::bool_constant<n::flag_v<int>>::value);
namespace n { bool b = flag_v<char>; }";
    add(&mut index, "u.cpp", src, false);
    let uses = |path, line, column| {
        let Answer::Matches { targets, .. } = index.references(path, line, column, 0) else {
            panic!("no references");
        };
        let mut sites: Vec<_> = (targets.iter())
            .map(|t| (t.path.to_owned(), t.span.line, t.span.columns[0]))
            .collect();
        sites.sort();
        sites
    };
    let own = uses("w.hpp", 1, 49);
    assert_eq!(own.len(), 3, "{own:?}");
    assert_eq!(uses("u.cpp", 2, 13), own);
    assert_eq!(uses("u.cpp", 4, 24), own);
}

#[test]
fn java_type_parameter_references_are_type_uses() {
    let mut index = Index::default();
    let src = "class R { void V() {} <V> V g(V v) { V(); return v; } }";
    add(&mut index, "R.java", src, false);
    let Answer::Matches { targets, .. } = index.references("R.java", 1, 24, 0) else {
        panic!("no references");
    };
    let columns: Vec<u32> = targets.iter().map(|t| t.span.columns[0]).collect();
    assert!(
        columns.contains(&31) && !columns.contains(&38),
        "{columns:?}"
    );
    // A record pattern and a declared type are uses of a local record.
    let src = "class R {
    int f(Object o) {
        record Pair(int a, int b) {}
        if (o instanceof Pair(int a, int b)) return a;
        Pair p = null;
        return switch (o) { case Pair(var a, var b) -> a; default -> 0; };
    }
}";
    add(&mut index, "P.java", src, false);
    let Answer::Matches { targets, .. } = index.references("P.java", 3, 16, 0) else {
        panic!("no references");
    };
    let lines: Vec<u32> = targets.iter().map(|t| t.span.line).collect();
    assert_eq!(lines, [4, 5, 6]);
}

#[test]
fn java_qualifiers_can_be_imported_types_or_lexical_values() {
    let mut index = java_bills();
    let path = "report/Printer.java";
    let src = "package report; import prices.Bill; import other.*;
class Printer {
  int run() { return Bill.cost() + Bill.tax; }
  Object method() { return Bill::cost; }
  int local(Invoice Bill) { return Bill.cost(); }
}";
    add(&mut index, path, src, false);
    for name in ["Bill.cost() +", "Bill.tax", "Bill::cost"] {
        let result = lookup(&index, path, src, name);
        assert!(
            matches!(&result, Answer::Jump {target,..} if target.path=="prices/Bill.java"),
            "{name}: {result:?}"
        );
    }
    assert!(
        matches!(lookup(&index, path, src, "Bill.cost();"), Answer::Jump {target,..} if target.path==path && target.span.line==5)
    );
    let src = "package report; import prices.Bill; class Local {
  Invoice Bill;
  int read() {return Bill.cost();}
}";
    add(&mut index, "Local.java", src, false);
    assert!(
        matches!(lookup(&index, "Local.java", src, "Bill.cost"), Answer::Jump {target,..} if target.span.line==2)
    );
}

#[test]
fn php_class_qualifiers_are_distinct_from_dollar_variables() {
    let mut index = Index::default();
    let src = r"<?php namespace Report; use Prices\Invoice as BILL;
function total($Bill) {
  $cls = Bill::class;
  return Bill::cost() + Bill::$tax + $Bill::cost();
}";
    add(&mut index, "print.php", src, false);
    add(
        &mut index,
        "sibling.php",
        "<?php namespace Report; class Bill {}",
        false,
    );
    add(
        &mut index,
        "dep.php",
        "<?php namespace Prices; class Invoice {}",
        false,
    );
    for name in ["Bill::class", "Bill::cost() +", "Bill::$tax"] {
        let result = lookup(&index, "print.php", src, name);
        assert!(
            matches!(&result, Answer::Jump {target,..} if target.path=="dep.php"),
            "{name}: {result:?}"
        );
    }
    assert!(
        matches!(lookup(&index, "print.php", src, "Bill::cost();"), Answer::Jump {target,..} if target.span.line==2)
    );
}

#[test]
fn generic_members_keep_their_receivers() {
    for (path, src, members, bare) in [
        (
            "a.cs",
            "class A {void Print<T>() {} void Run(B obj) {
         obj.Print(); obj.Print<int>(); obj?.Print<long>(); Print<string>(); }}",
            &["Print()", "Print<int>", "Print<long>"][..],
            "Print<string>",
        ),
        (
            "a.cpp",
            "template<class T> void get() {} template<class B> void run(B obj, B* p) {
         obj.get(); obj.get<int>(); p->get<long>(); obj.template get<char>(); get<float>(); }",
            &["get()", "get<int>", "get<long>", "get<char>"][..],
            "get<float>",
        ),
    ] {
        let mut index = Index::default();
        add(&mut index, path, src, false);
        for name in members {
            let result = lookup(&index, path, src, name);
            assert!(
                matches!(
                    result,
                    Answer::Matches {
                        badge: Badge::BestMatches,
                        ..
                    }
                ),
                "{name}: {result:?}"
            );
        }
        assert!(
            matches!(lookup(&index, path, src, bare), Answer::Jump {target,..} if target.span.line==1)
        );
    }
}

#[test]
fn catch_parameters_shadow_only_in_the_handler() {
    scoped_uses(
        "app.ts",
        "function run(error: unknown) {
  try {} catch (error: unknown) { log(§error); }
  return §error;
}",
        &[(2, 17), (1, 14)],
    );
    scoped_uses(
        "main.js",
        "const error = 1;
try {} catch (error) { log(§error); }
try {} catch ({message: error}) { log(§error); }
log(§error);",
        &[(2, 15), (3, 25), (1, 7)],
    );
}

#[test]
fn local_imports_shadow_outer_names_only_in_scope() {
    for (path, src, dep, other) in [
        (
            "src/lib.rs",
            "fn run() {}
fn caller() {
  use crate::dep::run;
  run();
  { let run = || {}; run(); }
}
fn other() { run(); }",
            "src/dep.rs",
            "pub fn run() {}",
        ),
        (
            "app.py",
            "def run(): pass
def caller():
  from dep import run
  run()
  def inner(run): run()

def other(): run()",
            "dep.py",
            "def run(): pass",
        ),
    ] {
        let mut index = Index::default();
        add(&mut index, path, src, false);
        add(&mut index, dep, other, false);
        for (line, expected_path, expected_line) in [(4, dep, 1), (5, path, 5), (7, path, 1)] {
            let row = src.lines().nth(line - 1).unwrap();
            let result = index.lookup(path, line as u32, row.rfind("run()").unwrap() as u32 + 1);
            assert!(
                matches!(&result, Answer::Jump {target,..} if target.path==expected_path && target.span.line==expected_line),
                "{path} {line}: {result:?}"
            );
        }
    }
}

#[test]
fn conflicting_local_imports_do_not_fall_back_to_a_global() {
    let mut index = Index::default();
    let src = "def run(): pass
def caller(flag):
  if flag:
    from dep import work as run
  else:
    from other import run
  run()";
    add(&mut index, "app.py", src, false);
    add(&mut index, "dep.py", "def work(): pass", false);
    add(&mut index, "other.py", "def run(): pass", false);
    assert!(
        matches!(lookup(&index,"app.py",src,"run()"), Answer::Matches {targets,..} if targets.len()==2)
    );
    let src = "fn run() {} fn caller() { use crate::missing::run; run(); }";
    add(&mut index, "src/lib.rs", src, false);
    assert!(!matches!(
        lookup(&index, "src/lib.rs", src, "run()"),
        Answer::Jump { .. }
    ));
    let src = "def caller(run, flag):
  if flag:
    from other import run
  run()";
    add(&mut index, "conditional.py", src, false);
    assert!(
        matches!(lookup(&index,"conditional.py",src,"run()"), Answer::Matches {targets,..} if targets.len()==2)
    );
    let src = "def caller(run, flag):
  if flag:
    import other as run
  return run";
    add(&mut index, "module.py", src, false);
    assert!(!matches!(
        lookup(&index, "module.py", src, "run"),
        Answer::Jump { .. }
    ));
}

#[test]
fn python_class_import_is_not_a_method_local() {
    let mut index = Index::default();
    let src = "def run(): pass
class Service:
  from dep import run
  def call(self): run()";
    add(&mut index, "app.py", src, false);
    add(&mut index, "dep.py", "def run(): pass", false);
    assert!(
        matches!(lookup(&index,"app.py",src,"run()"), Answer::Jump{target,..} if target.path=="app.py" && target.span.line == 1)
    );
}

#[test]
fn python_loop_targets_survive_the_loop() {
    scoped_uses(
        "loop.py",
        "x = 0
def run(rows):
  for x, y in rows:
    print(§x)
  return §x, §y
print(§x)",
        &[(3, 7), (3, 7), (3, 10), (1, 1)],
    );
    scoped_uses(
        "iterable.py",
        "def run(items):
  for items in §items:
    pass",
        &[(1, 9)],
    );
}

#[test]
fn c_variables_are_visible_after_each_complete_declarator() {
    for path in ["main.c", "main.cpp"] {
        scoped_uses(
            path,
            "char count;
int run() {
  int count = sizeof(§count), next = sizeof(§count);
  { char count[sizeof(§count)]; return sizeof(§count); }
}",
            &[(3, 7), (3, 7), (3, 7), (4, 10)],
        );
    }
}

// Type-only constructor references, destructured defaults and Python scope boundaries.
#[test]
fn java_constructor_references_require_a_type() {
    let mut index = java_bills();
    let path = "report/App.java";
    let src = "package report;
import prices.Bill;
import java.util.function.Supplier;
class App {
  String Bill = \"value\";
  Supplier<prices.Bill> ctor() { return Bill::new; }
  Supplier<prices.Bill> generic(String Bill) { return Bill::/* ctor */<String>new; }
  Supplier<String> method() { return Bill::trim; }
  int length() { return Bill.length(); }
}";
    add(&mut index, path, src, false);
    for (expr, expected) in [
        ("Bill::new", ("prices/Bill.java", 1)),
        ("Bill::/* ctor */<String>new", ("prices/Bill.java", 1)),
        ("Bill::trim", (path, 5)),
        ("Bill.length", (path, 5)),
    ] {
        let result = lookup(&index, path, src, expr);
        let Answer::Jump { target, .. } = result else {
            panic!("{expr}: {result:?}");
        };
        assert_eq!((target.path, target.span.line), expected, "{expr}");
    }
}

#[test]
fn catch_shorthand_defaults_bind_only_the_left_side() {
    for path in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        scoped_uses(
            path,
            "const message = 'outer';
const fallback = 'default';
try {} catch ({message = §fallback}) {
  log(§message, §fallback);
  try {} catch ({reason: {message = 'inner'}}) { log(§message); }
  log(§message);
}
try {} catch ({reason: message = 'inner'}) { log(§message); }
try {} catch ({message}) { log(§message); }
log(§message);",
            &[
                (2, 7),
                (3, 16),
                (2, 7),
                (5, 27),
                (3, 16),
                (8, 24),
                (9, 16),
                (1, 7),
            ],
        );
    }
}

#[test]
fn python_class_imports_are_visible_only_while_executing_the_body() {
    let mut index = Index::default();
    let src = "def ping(): return 'outer'
class Config:
    before = ping(); from dep import ping
    value = ping()
    def method(self, default=ping()): return ping()
    later = lambda: ping()
    items = [ping() # result
             for i in ping()]
    class Nested:
        value = ping()
def outer():
    class Inner:
        from dep import ping
        value = ping()
    return ping()";
    add(&mut index, "app.py", src, false);
    add(&mut index, "dep.py", "def ping(): return 'inner'", false);
    for (line, row) in src.lines().enumerate() {
        for (col, _) in row.match_indices("ping()") {
            let line = line as u32 + 1;
            let expected = match line {
                4 | 8 | 14 => "dep.py",
                5 if row[..col].ends_with("default=") => "dep.py",
                _ => "app.py",
            };
            let result = index.lookup("app.py", line, col as u32 + 1);
            assert!(
                matches!(&result, Answer::Jump {target,..} if target.path == expected && target.span.line == 1),
                "{line} {col}: {result:?}"
            );
        }
    }
}

#[test]
fn python_imports_with_competing_bindings_offer_both_targets() {
    let mut index = Index::default();
    add(&mut index, "dep.py", "def ping(): pass", false);
    for (path, src, expected) in [
        (
            "conditional.py",
            "def ping(): pass
class Config:
    if flag:
        from dep import ping
    value = ping()",
            1,
        ),
        (
            "assignment.py",
            "class Config:
    from dep import ping
    ping = lambda: 0
    value = ping()",
            3,
        ),
        (
            "module.py",
            "def ping(): pass
def read(): return ping()
from dep import ping",
            1,
        ),
    ] {
        add(&mut index, path, src, false);
        let result = lookup(&index, path, src, "ping()");
        let Answer::Matches { targets, .. } = result else {
            panic!("{path}: {result:?}");
        };
        assert_eq!(
            targets
                .iter()
                .map(|t| (t.path, t.span.line))
                .collect::<Vec<_>>(),
            [(path, expected), ("dep.py", 1)]
        );
    }
}

#[test]
fn python_closures_capture_later_imports_and_loop_targets() {
    let mut index = Index::default();
    let src = "def ping(): return 'outer'
def run():
    def read(): return ping()
    later = lambda: ping()
    from dep import compute as ping
    return read(), later()";
    add(&mut index, "app.py", src, false);
    add(&mut index, "dep.py", "def compute(): return 'inner'", false);
    for line in [3, 4] {
        let col = src.lines().nth(line - 1).unwrap().find("ping").unwrap();
        let result = index.lookup("app.py", line as u32, col as u32 + 1);
        assert!(
            matches!(&result, Answer::Jump {target,..} if target.path=="dep.py"),
            "{result:?}"
        );
    }
    scoped_uses(
        "loop.py",
        "x = 0
def run(rows):
    def read(): return §x
    later = lambda: §x
    if rows:
        for x in rows: pass
    return read(), later()
print(§x)",
        &[(6, 13), (6, 13), (1, 1)],
    );
}

#[test]
fn python_conditional_module_loop_can_leave_either_binding() {
    let mut index = Index::default();
    let src = "x = -1
if __name__ == '__main__':
    for x in [x, 2]:
        print(x)
print(x)";
    add(&mut index, "main.py", src, false);
    for (line, col, expected) in [(3, 15, 1), (4, 15, 3)] {
        let result = index.lookup("main.py", line, col);
        assert!(
            matches!(&result, Answer::Jump {target,..} if target.span.line==expected),
            "{result:?}"
        );
    }
    let Answer::Matches { targets, .. } = index.lookup("main.py", 5, 7) else {
        panic!("the suite or the loop might not run");
    };
    assert_eq!(
        targets.iter().map(|t| t.span.line).collect::<Vec<_>>(),
        [1, 3]
    );
}

#[test]
fn java_handler_lifetimes() {
    scoped_uses(
        "Demo.java",
        r#"class Demo {
    Exception problem;
    void run(int mode) {
        try { use(§mode); }
        catch (IllegalArgumentException | IllegalStateException problem) { use(§problem); }
        catch (Exception other) { use(§problem); }
        finally { use(§problem); }
        use(§problem);
    }
}"#,
        &[(3, 18), (5, 65), (2, 15), (2, 15), (2, 15)],
    );
}

#[test]
fn cpp_handler_lifetimes() {
    scoped_uses(
        "demo.cpp",
        r#"int code;
void run(int mode) {
    try { use(§mode); }
    catch (const int& code) { use(§code); }
    catch (...) { use(§code); }
    use(§code);
}"#,
        &[(2, 14), (4, 23), (1, 5), (1, 5)],
    );
}

#[test]
fn java_resource_lifetimes() {
    scoped_uses(
        "Reader.java",
        r#"class Reader {
    Stream input;
    void run() {
        try (Stream input = open(); Stream copy = wrap(§input)) {
            use(§input);
        } catch (Exception e) { use(§input); }
        finally { use(§input); }
        use(§input);
    }
}"#,
        &[(4, 21), (4, 21), (2, 12), (2, 12), (2, 12)],
    );
}

#[test]
fn java_switch_local_lifetimes() {
    scoped_uses(
        "Demo.java",
        r#"class Demo {
    int count;
    void run(int mode) {
        switch (mode) {
            case 0:
                int count = 3;
                use(§count);
                break;
            default:
                §count = 7;
                use(§count);
        }
        use(§count);
    }
}"#,
        &[(6, 21), (6, 21), (6, 21), (2, 9)],
    );
}

#[test]
fn cpp_condition_lifetimes() {
    scoped_uses(
        "demo.cpp",
        r#"int code;
void run() {
    switch (int code = read()) { default: use(§code); }
    use(§code);
    while (int code = read()) { use(§code); }
    use(§code);
}"#,
        &[(3, 17), (1, 5), (5, 16), (1, 5)],
    );
}

#[test]
fn java_lambda_lifetimes() {
    scoped_uses(
        "Demo.java",
        r#"class Demo {
    int n;
    void run() {
        apply(n -> §n + this.§n);
        apply((n) -> { use(§n); });
        apply((int n) -> §n);
        use(§n);
    }
}"#,
        &[(4, 15), (2, 9), (5, 16), (6, 20), (2, 9)],
    );
}

#[test]
fn java_pattern_lifetimes() {
    scoped_uses(
        "Demo.java",
        r#"class Demo {
    String text;
    void run(Object x) {
        if (x instanceof String text && ok(§text)) use(§text);
        else use(§text);
        use(§text);
        if (!(x instanceof String text)) use(§text);
        else use(§text);
        use(§text);
        if (!(x instanceof String text) || !ok(§text)) { use(§text); return; }
        use(§text);
    }
}"#,
        &[
            (4, 33),
            (4, 33),
            (2, 12),
            (2, 12),
            (2, 12),
            (7, 35),
            (2, 12),
            (10, 35),
            (2, 12),
            (10, 35),
        ],
    );
}

#[test]
fn java_case_pattern_lifetimes() {
    scoped_uses(
        "Demo.java",
        r#"class Demo {
    String text;
    void run(Object x) {
        switch (x) {
            case String text when ok(§text) -> use(§text);
            case Box(String text) -> use(§text);
            default -> use(§text);
        }
        switch (x) {
            case String text: use(§text); break;
            default: use(§text);
        }
        use(§text);
    }
}"#,
        &[
            (5, 25),
            (5, 25),
            (6, 29),
            (2, 12),
            (10, 25),
            (2, 12),
            (2, 12),
        ],
    );
}

#[test]
fn cpp_lambda_capture_scope() {
    scoped_uses(
        "demo.cpp",
        r#"int main() {
    int values[] = {3};
    for (int value : values) {
        auto show = [value = §value + 10] {
            use(§value);
        };
        use(§value);
    }
}"#,
        &[(3, 14), (4, 22), (3, 14)],
    );
    scoped_uses(
        "demo.cpp",
        r#"int value;
void run() {
    for (auto [value, other] : pairs) {
        auto f = [&value = §other, copy = §value]<class T>(T x) {
            auto g = [value = §value + x] { use(§value); };
            use(§value);
        };
        auto h = [§value, &§other] { use(§value, §other); };
        use(§value);
    }
    auto k = [value = 7] { use(§value); };
    use(§value);
}"#,
        &[
            (3, 23),
            (3, 16),
            (4, 20),
            (5, 23),
            (4, 20),
            (3, 16),
            (3, 23),
            (3, 16),
            (3, 23),
            (3, 16),
            (11, 15),
            (1, 5),
        ],
    );
}

#[test]
fn cpp_direct_captures_with_unrelated_syntax() {
    for prefix in [
        "int values[size()];",
        "int unfinished[size() + ];",
        "auto unfinished = [other()] { return other; };",
        "int* allocate() { return new int[size()]; }",
        "[[nodiscard]] int read(int* a) { return a[size()]; }",
        "#define API\nAPI int check() { return 1; }",
        "int incomplete = ;",
    ] {
        for init in ["value{§value + 1}", "value(§value + 1)"] {
            let line = prefix.lines().count() as u32 + 2;
            scoped_uses(
                "demo.cpp",
                &format!(
                    "constexpr int size() {{ return 3; }}
{prefix}
int run(int value) {{
    auto next = [{init}] {{
        return §value;
    }};
    return next() + §value;
}}"
                ),
                &[(line, 13), (line + 1, 18), (line, 13)],
            );
        }
    }
}

#[test]
fn cpp_damaged_capture_lists_possible_bindings() {
    for init in ["value()", "value{value +}"] {
        let mut index = Index::default();
        let src = format!(
            "int run(int value) {{
    auto f = [{init}] {{
        return value;
    }};
    return value;
}}"
        );
        add(&mut index, "demo.cpp", &src, false);
        let Answer::Matches {
            badge: Badge::BestMatches,
            targets,
            ..
        } = index.lookup("demo.cpp", 3, 16)
        else {
            panic!("unexpected jump or missing candidates for {init}");
        };
        assert_eq!(
            targets.iter().map(|t| t.span.line).collect::<Vec<_>>(),
            [2, 1]
        );
        assert!(
            matches!(index.lookup("demo.cpp", 5, 12), Answer::Jump { target, .. } if target.span.line == 1)
        );
    }
}

#[test]
fn cpp_direct_captures_in_braced_declarations() {
    for declaration in [
        "auto f{",
        "std::function<int()> f{",
        "auto f = std::function<int()>{",
    ] {
        for init in ["value(§value + 1)", "value{§value + 1}"] {
            scoped_uses(
                "demo.cpp",
                &format!(
                    "int run(int value) {{
    {declaration}[{init}] {{ return §value; }}}};
    return f() + §value;
}}"
                ),
                &[(1, 13), (2, declaration.len() as u32 + 6), (1, 13)],
            );
        }
    }
}

#[test]
fn cpp_reference_init_captures_in_braces() {
    for prefix in [
        "auto f{[",
        "auto f = Box{[",
        "std::function<int()> f{[",
        "auto f{[&other, ",
        "auto f{[=, ",
        "auto f{[copy = value, ",
    ] {
        let capture = (2, prefix.len() as u32 + 6);
        for init in ["(§other)", "{§other}", " = §other"] {
            scoped_uses(
                "demo.cpp",
                &format!(
                    "int run(int value, int other) {{
    {prefix}&§value{init}]() -> int {{
        return §value;
    }}}};
    return §value;
}}"
                ),
                &[capture, (1, 24), capture, (1, 13)],
            );
        }
    }
}

#[test]
fn cpp_nested_reference_init_captures() {
    scoped_uses(
        "demo.cpp",
        "int run(int value, int other) {
    auto f{[& /* ] */ value(§other), copy{§value}] {
        auto g{[&x = §value, &value(§value)] {
            return §value + §x;
        }};
        return g() + §value + §copy;
    }};
    return f() + §value;
}",
        &[
            (1, 24),
            (1, 13),
            (2, 23),
            (2, 23),
            (3, 30),
            (3, 18),
            (2, 23),
            (2, 37),
            (1, 13),
        ],
    );
}

#[test]
fn cpp_direct_captures_across_recovery_nodes() {
    scoped_uses(
        "demo.cpp",
        "int run(int value) {
    auto f = std::bind([value{§value + 1},
        copy /* ] */ {§value}] { return §value + §copy; });
    return f() + §value;
}",
        &[(1, 13), (1, 13), (2, 25), (3, 9), (1, 13)],
    );
}

#[test]
fn cpp_nested_direct_captures_and_subscripts() {
    scoped_uses(
        "demo.cpp",
        "int run(int value) {
    int a[width()]{};
    auto f{[value{
        [value(§value + a[index(§value)])] { return §value; }()
    }, copy(§value)] { return §value + §copy; }};
    return f() + §value;
}",
        &[(1, 13), (1, 13), (4, 10), (1, 13), (3, 13), (5, 8), (1, 13)],
    );
}

#[test]
fn cpp_direct_captures_with_a_pack() {
    for pack in ["...xs(xs)", "&...xs{xs}"] {
        scoped_uses(
            "demo.cpp",
            &format!(
                "template<class... T> int run(int value, T... xs) {{
    auto f{{[value{{§value}}, {pack}] {{
        return §value + (§xs + ...);
    }}}};
    return f() + §value;
}}"
            ),
            &[
                (1, 34),
                (2, 13),
                (2, if pack.starts_with('&') { 31 } else { 30 }),
                (1, 34),
            ],
        );
    }
}

#[test]
fn cpp_lambda_direct_initialization() {
    for init in ["value{§value + 1}", "value(§value + 1)", "&value(§value)"] {
        scoped_uses(
            "demo.cpp",
            &format!(
                "void run(int value) {{
    auto f = [{init}] {{ use(§value); }};
    use(table[index(§value)]);
}}"
            ),
            &[
                (1, 14),
                (2, if init.starts_with('&') { 16 } else { 15 }),
                (1, 14),
            ],
        );
    }
}

#[test]
fn cpp_range_lifetimes() {
    scoped_uses(
        "demo.cpp",
        r#"int code, key, value;
void run() {
    for (int code : items(§code)) use(§code);
    for (const auto& code : items(§code)) {
        { int code = 1; use(§code); }
        use(§code);
    }
    for (int code = 42; auto& [key, value] : pairs(§code, §key)) {
        use(§code, §key, §value);
    }
    use(§code, §key, §value);
}"#,
        &[
            (1, 5),
            (3, 14),
            (1, 5),
            (5, 15),
            (4, 22),
            (8, 14),
            (1, 11),
            (8, 14),
            (8, 32),
            (8, 37),
            (1, 5),
            (1, 11),
            (1, 16),
        ],
    );
}

#[test]
fn java_conditional_pattern_paths() {
    scoped_uses(
        "Demo.java",
        r#"class Demo {
    String text;
    void run(Object x) {
        use(x instanceof String text ? §text : §text);
        if (x instanceof String text || ok(§text)) use(§text);
        while (x instanceof Box(String text)) use(§text);
        use(§text);
        if (x instanceof String text) use(§text);
        else throw new Failure();
        use(§text);
    }
}"#,
        &[
            (4, 33),
            (2, 12),
            (2, 12),
            (2, 12),
            (6, 40),
            (2, 12),
            (8, 33),
            (8, 33),
        ],
    );
}

#[test]
fn java_uncertain_pattern_exit_lists_both_names() {
    let mut index = Index::default();
    let src = r#"class Demo {
    String text;
    void run(Object x) {
        if (!(x instanceof String text)) {
            if (ok()) return; else throw new Failure();
        }
        use(text);
    }
}"#;
    add(&mut index, "Demo.java", src, false);
    let Answer::Matches {
        badge: Badge::BestMatches,
        targets,
        ..
    } = lookup(&index, "Demo.java", src, "text")
    else {
        panic!("a complex guard must not silently jump to the field");
    };
    assert_eq!(
        targets.iter().map(|t| t.span.line).collect::<Vec<_>>(),
        [4, 2]
    );
}

#[test]
fn attached_documentation() {
    for (path, source) in [
        (
            "x.rs",
            "/// Read 🍐\n/// from disk.\n#[inline]\nfn read() {}",
        ),
        (
            "x.js",
            "/** Read 🍐\n * from disk. */\nexport function read() {}",
        ),
        (
            "x.ts",
            "class Reader {\n/** Read 🍐 from disk. */\n@memo\nread() {}\n}",
        ),
        (
            "x.tsx",
            "/** Read 🍐 from disk. */\nexport const read = () => 1",
        ),
        ("x.jsx", "// Read 🍐 from disk.\nfunction read() {}"),
        (
            "x.py",
            "@memo\ndef read():\n    # note\n    \"\"\"Read 🍐\n    from disk.\"\"\"",
        ),
        (
            "x.go",
            "package main\n// Read 🍐 from disk.\nfunc read() {}",
        ),
        (
            "x.c",
            "/* Read 🍐 from disk. */\nint read(void) {return 1;}",
        ),
        (
            "x.cpp",
            "/// Read 🍐 from disk.\ntemplate<class T> T read() {return T();}",
        ),
        (
            "X.java",
            "class X {\n/** Read 🍐 from disk. */\n@Override public void read() {}\n}",
        ),
        (
            "X.cs",
            "class X {\n/// Read 🍐 from disk.\n[Test] public void read() {}\n}",
        ),
        (
            "x.php",
            "<?php\n/** Read 🍐 from disk. */\nfunction read() {}",
        ),
    ] {
        let mut index = Index::default();
        add(&mut index, path, source, false);
        let answer = lookup(&index, path, source, "read");
        assert!(
            matches!(&answer,Answer::Jump{target,..} if target.documentation==Some("Read 🍐 from disk.")),
            "{path} {answer:?}"
        );
    }
}

#[test]
fn documentation_belongs_to_the_declaration() {
    let long = "🍐".repeat(600);
    for (path, source, expected) in [
        ("x.rs", "//! Crate header\nfn read() {}", None),
        ("x.rs", "/// Detached\n\nfn read() {}", None),
        (
            "x.rs",
            "#[doc = \"Reads.\"]\n#[inline]\nfn read() {}",
            Some("Reads."),
        ),
        ("x.js", "doWork(); // trailing\nfunction read() {}", None),
        ("x.js", "/**/\nfunction read() {}", None),
        ("x.ts", "/* Copyright 1999 */\nfunction read() {}", None),
        (
            "x.ts",
            "/** unrelated */\nlet other=1;\nfunction read() {}",
            None,
        ),
        ("x.py", "# Reads.\n@memo\ndef read(): pass", Some("Reads.")),
        ("x.py", "def read():\n    work()\n    'later'", None),
        ("x.py", "def read(): f'computed {x}'", None),
        ("x.py", "def read(): b'bytes'", None),
        ("x.py", "def read(): ''", None),
        ("x.py", "def read(): r'<img> 🍐'", Some("<img> 🍐")),
        (
            "x.c",
            &format!("/* {long} */\nint read() {{return 0;}}"),
            Some(format!("{}…", "🍐".repeat(320)).as_str()),
        ),
    ] {
        let mut index = Index::default();
        add(&mut index, path, source, false);
        let answer = lookup(&index, path, source, "read");
        assert!(
            matches!(&answer,Answer::Jump{target,..} if target.documentation==expected),
            "{path} {answer:?}"
        );
    }
}

#[test]
fn documentation_separates_headers_and_directives() {
    check_documentation(&[
        ("x.py", "# coding=utf-8\ndef read(): pass", None),
        (
            "x.py",
            "# coding: utf-8\n# Reads.\ndef read(): pass",
            Some("Reads."),
        ),
        ("x.js", "/** @module taxes */\nfunction read() {}", None),
        (
            "x.ts",
            "/** Taxes.\n * @module taxes */\nexport function read() {}",
            None,
        ),
        (
            "x.rs",
            "// SPDX-License-Identifier: MIT\n/// Reads.\nfn read() {}",
            Some("Reads."),
        ),
        (
            "x.rs",
            "// Implementation note\n/// Reads.\nfn read() {}",
            Some("Reads."),
        ),
        (
            "x.rs",
            "// Copyright 2025\n#[doc = \"Reads.\"]\nfn read() {}",
            Some("Reads."),
        ),
        (
            "x.go",
            "package x\n// Reads.\n//go:noinline\nfunc read() {}",
            Some("Reads."),
        ),
        ("x.go", "package x\n//go:noinline\nfunc read() {}", None),
        (
            "x.cpp",
            "/// Reads.\n// clang-format off\nint read() {return 1;}",
            Some("Reads."),
        ),
    ]);
}

#[test]
fn documentation_distinguishes_notices_from_descriptions() {
    check_documentation(&[
        ("x.py", "# encoding: utf-8\ndef read(): pass", None),
        (
            "x.py",
            "#!/usr/bin/python3\n# vim: set fileencoding=utf-8 :\ndef read(): pass",
            None,
        ),
        (
            "x.py",
            "# Copyright 2026\n# All rights reserved.\ndef read(): pass",
            None,
        ),
        (
            "x.js",
            "// Copyright 2026\n// All rights reserved.\nfunction read() {}",
            None,
        ),
        (
            "x.py",
            "# Copyright 2026\n# All rights reserved.\n# Reads.\ndef read(): pass",
            Some("Reads."),
        ),
        (
            "x.js",
            "/** Licensed under the MIT license. */\nfunction read() {}",
            None,
        ),
        ("x.js", "// License: Apache-2.0\nfunction read() {}", None),
        (
            "x.go",
            "package x\n// License returns the active license.\nfunc read() {}",
            Some("License returns the active license."),
        ),
        (
            "x.js",
            "/** License manager for members. */\nfunction read() {}",
            Some("License manager for members."),
        ),
        (
            "x.py",
            "import io\n\n# Encoding: UTF-8 by default.\ndef read(): pass",
            Some("Encoding: UTF-8 by default."),
        ),
    ]);
}

#[test]
fn documentation_checks_each_decorator_and_attribute_gap() {
    check_documentation(&[
        (
            "X.java",
            "class X {\n/** Old */\n@Test\n// Reads.\nvoid read() {} }",
            Some("Reads."),
        ),
        (
            "x.php",
            "<?php\n/** Old */\n#[Test]\n\n#[Memo]\nfunction read() {}",
            None,
        ),
        ("x.py", "# Old\n@cache\n\ndef read(): pass", None),
        ("x.py", "# Old\n@cache\n\n@memo\ndef read(): pass", None),
        (
            "x.py",
            "# Old\n@cache\n# Reads.\ndef read(): pass",
            Some("Reads."),
        ),
        (
            "x.py",
            "# Reads.\n@cache\n@memo\ndef read(): pass",
            Some("Reads."),
        ),
        ("x.py", "# Old\n@cache # trailing\ndef read(): pass", None),
        (
            "x.rs",
            "// Old\n#[inline]\n// Reads.\nfn read() {}",
            Some("Reads."),
        ),
        ("x.ts", "class X {\n/** Old */\n@memo\n\nread() {} }", None),
        (
            "x.js",
            "class X {\n/** Old */\n@memo\n// Reads.\nread() {} }",
            Some("Reads."),
        ),
        (
            "X.java",
            "class X {\n/** Old */\n@Test\n\npublic void read() {} }",
            None,
        ),
        (
            "X.cs",
            "class X {\n/// Old\n[Test]\n// Reads.\npublic void read() {} }",
            Some("Reads."),
        ),
        (
            "x.php",
            "<?php\n/** Old */\n#[Test]\n\nfunction read() {}",
            None,
        ),
    ]);
}

#[test]
fn documentation_across_exported_class_decorators() {
    for path in ["x.ts", "x.tsx", "x.js", "x.jsx"] {
        for prefix in [
            "export default\n@sealed",
            "export @sealed",
            "export\n@sealed",
            "@sealed\nexport default",
        ] {
            for (gap, expected) in [
                ("", Some("Outer.")),
                ("\n", None),
                ("/** Nearest. */\n", Some("Nearest.")),
                ("// Nearest.\n", Some("Nearest.")),
            ] {
                let source = format!(
                    "/** Outer. */\n{prefix}\n{gap}class read {{}}\nconst amount = new read();"
                );
                check_documentation(&[(path, &source, expected)]);
            }
        }
        for (prefix, expected) in [
            ("export default\n\n@sealed", None),
            ("export default\n// Reads.\n@sealed", Some("Reads.")),
            ("@sealed\n\nexport default", None),
            ("@sealed\n/** Reads. */\nexport default", Some("Reads.")),
            ("export default @sealed // trailing", None),
            ("prepare();\n@sealed", None),
        ] {
            let source =
                format!("/** Outer. */\n{prefix}\nclass read {{}}\nconst amount = new read();");
            check_documentation(&[(path, &source, expected)]);
        }
    }
}

#[test]
fn documentation_across_exported_functions() {
    for path in ["x.ts", "x.tsx", "x.js", "x.jsx"] {
        for kind in ["function", "async function", "function*", "async function*"] {
            for (prefix, expected) in [
                ("export default", Some("Outer.")),
                ("export default\n", Some("Outer.")),
                ("export default\n\n", None),
                ("export default\n/** Nearest. */\n", Some("Nearest.")),
                ("export default\n// Nearest.\n", Some("Nearest.")),
                ("export default // trailing\n", None),
                ("export default\n/* prettier-ignore */\n", Some("Outer.")),
                ("export /* trailing */ ", None),
            ] {
                let source = format!(
                    "/** Outer. */\n{prefix} {kind} read() {{ return 5; }}\nconst due = read();"
                );
                check_documentation(&[(path, &source, expected)]);
            }
        }
    }
}

#[test]
fn documentation_on_each_javascript_variable() {
    for path in ["x.ts", "x.tsx", "x.js", "x.jsx"] {
        for keyword in ["const", "let", "var"] {
            for export in ["", "export "] {
                let source = format!(
                    "/** Before tax. */\n{export}{keyword} subtotal = 5,\n  /** With tax. */\n  price = subtotal + 1,\n  // In cents.\n  cents = price * 100;\nconst bill = [subtotal, price, cents];"
                );
                let mut index = Index::default();
                add(&mut index, path, &source, false);
                for (name, line, doc) in [
                    ("subtotal", 2, "Before tax."),
                    ("price", 4, "With tax."),
                    ("cents", 6, "In cents."),
                ] {
                    let Answer::Jump { target, .. } = lookup(&index, path, &source, name) else {
                        panic!("unresolved {name} in {path} {source}");
                    };
                    assert_eq!(target.span.line, line);
                    assert_eq!(target.documentation, Some(doc), "{name} in {path} {source}");
                }
            }
        }
    }
}

#[test]
fn documentation_stops_at_a_javascript_variable_separator() {
    for path in ["x.ts", "x.tsx", "x.js", "x.jsx"] {
        for (prefix, expected) in [
            ("let first = 1,", None),
            ("export const first = 1,\n\n", None),
            ("var first = 1,\n// Detached.\n\n", None),
            ("const first = 1, // trailing\n", None),
            ("let first = 1,\n// Second.\nsecond = 2,\n", None),
            ("export const\n/** Nearest. */\n", Some("Nearest.")),
            ("export const\n\n", None),
            ("export const\n/* prettier-ignore */\n", Some("Outer.")),
        ] {
            let source = format!("/** Outer. */\n{prefix} read = 5;\nconst due = read;");
            check_documentation(&[(path, &source, expected)]);
        }
    }
}

#[test]
fn documentation_on_each_c_and_cpp_declarator() {
    for path in ["x.c", "x.cpp"] {
        for (first, second, use_site) in [
            (
                "int subtotal = 5",
                "read = 6",
                "int due(void) { return read; }",
            ),
            (
                "int subtotal(void)",
                "read(void)",
                "int due(void) { return read(); }",
            ),
            ("int *subtotal", "*read", "int *due(void) { return read; }"),
            (
                "int subtotal[2] = {1, 2}",
                "read[1]",
                "int due(void) { return read[0]; }",
            ),
            (
                "typedef int Subtotal",
                "read",
                "read due(void) { return 0; }",
            ),
            (
                "typedef int (*Subtotal)(int, int)",
                "(*read)(int)",
                "read due(void) { return 0; }",
            ),
        ] {
            let wrapped = first.starts_with("typedef ").then_some("Totals.");
            for (between, expected) in [
                ("\n  /** With tax. */\n", Some("With tax.")),
                ("\n  /// With tax.\n", Some("With tax.")),
                ("\n  // Detached.\n\n", None),
                (" // trailing\n", None),
                (" /* trailing */ ", None),
                ("\n\n", None),
                ("\n", wrapped),
                (" ", Some("Totals.")),
            ] {
                let source = format!("/** Totals. */\n{first},{between}  {second};\n{use_site}");
                check_documentation(&[(path, &source, expected)]);
            }
        }
    }
}

#[test]
fn documentation_stays_with_the_declared_name_in_a_group() {
    for path in ["x.c", "x.cpp"] {
        let source = "/// Before tax.\nint subtotal = 5,\n  /** With tax. */\n  price = 6,\n  count = 1;\nint due(void) { return subtotal + price * count; }";
        let mut index = Index::default();
        add(&mut index, path, source, false);
        for (name, line, doc) in [
            ("subtotal", 2, Some("Before tax.")),
            ("price", 4, Some("With tax.")),
            ("count", 5, None),
        ] {
            let Answer::Jump { target, .. } = lookup(&index, path, source, name) else {
                panic!("unresolved {name} in {path}");
            };
            assert_eq!(target.span.line, line);
            assert_eq!(target.documentation, doc, "{name} in {path}");
        }
    }
}

#[test]
fn documentation_between_the_type_and_first_declarator() {
    for path in ["x.c", "x.cpp"] {
        for (gap, expected) in [
            ("\n", Some("Outer.")),
            ("\n\n", None),
            ("\n  /** Nearest. */\n", Some("Nearest.")),
            (" // Trailing.\n", None),
        ] {
            let source = format!(
                "/** Outer. */\nint{gap}  *read,\n  /** Next. */\n  *next;\nint *due(void) {{ return read; }}"
            );
            check_documentation(&[(path, &source, expected)]);
            let source = format!(
                "/** Outer. */\nint{gap}  *first, *read;\nint *due(void) {{ return read; }}"
            );
            check_documentation(&[(path, &source, expected)]);
        }
    }
}

#[test]
fn documentation_between_c_and_cpp_specifiers() {
    for path in ["x.c", "x.cpp"] {
        for (prefix, rest) in [
            ("int", "const read = 4;\nint due(void) { return read; }"),
            (
                "static",
                "int read(void) { return 4; }\nint due(void) { return read(); }",
            ),
            (
                "static int",
                "inline read(void) { return 4; }\nint due(void) { return read(); }",
            ),
            ("typedef", "int First,\n    *read;\nread due;"),
        ] {
            for (gap, expected) in [
                ("\n/** Near. */\n", Some("Near.")),
                ("\n\n", None),
                (" // Trailing.\n", None),
                ("\n", Some("Outer.")),
            ] {
                let source = format!("/// Outer.\n{prefix}{gap}{rest}");
                check_documentation(&[(path, &source, expected)]);
            }
        }
    }
}

#[test]
fn documentation_inside_a_multiword_c_or_cpp_type() {
    for path in ["x.c", "x.cpp"] {
        for (gap, expected) in [
            ("\n/// Near.\n", Some("Near.")),
            ("\n\n", None),
            ("\n", Some("Outer.")),
        ] {
            let source = format!(
                "/// Outer.\nstatic unsigned{gap}long int const first = 3, read = 4;\nlong due(void) {{ return read; }}"
            );
            check_documentation(&[(path, &source, expected)]);
        }
        check_documentation(&[(
            path,
            "/// Outer.\nunsigned\n/// Earlier.\nlong\n/// Near.\nint read;\nint due(void) { return read; }",
            Some("Near."),
        )]);
    }
}

#[test]
fn documentation_between_a_qualifier_and_its_type_name() {
    for path in ["x.c", "x.cpp"] {
        check_documentation(&[
            (
                path,
                "struct Item { int n; };\n/// Outer.\nstruct\n/// Near.\nItem *read;\nstruct Item *due(void) { return read; }",
                Some("Near."),
            ),
            (
                path,
                "/// Outer.\nstruct Item {\n/// Field.\nint n;\n} read;\nint due(void) { return read.n; }",
                Some("Outer."),
            ),
        ]);
    }
    for (gap, expected) in [("\n/// Near.\n", Some("Near.")), ("\n\n", None)] {
        let source = format!(
            "namespace order::tax {{ using Cents = int; }}\n/// Outer.\ntypename order::tax::{gap}Cents read = 4;\nint due() {{ return read; }}"
        );
        check_documentation(&[("x.cpp", &source, expected)]);
    }
}

#[test]
fn documentation_stops_sharing_at_an_interrupted_middle_alias() {
    for path in ["x.c", "x.cpp"] {
        for (prefix, suffix) in [
            ("int First, *", "Middle,\n  *read;"),
            ("int (*First)(int), (*", "Middle)(int),\n  (*read)(int);"),
        ] {
            for (gap, expected) in [
                ("\n/** Middle only. */\n", None),
                ("\n\n", None),
                (" // Trailing.\n", None),
                ("\n", Some("Shared.")),
            ] {
                let source = format!("/// Shared.\ntypedef {prefix}{gap}{suffix}\nread due;");
                check_documentation(&[(path, &source, expected)]);
            }
        }
        check_documentation(&[(
            path,
            "/// Shared.\ntypedef int First, (*Middle)(\n  /// Parameter.\n  int n),\n  *read;\nread due;",
            Some("Shared."),
        )]);
    }
}

#[test]
fn documentation_separates_aliases_at_a_gap_before_a_suffix() {
    for path in ["x.c", "x.cpp"] {
        for middle in [
            "(*Middle)\n\n(int)",
            "(*Middle\n/// Note.\n)(int)",
            "Middle\n\n[2]",
        ] {
            let source =
                format!("/// Shared.\ntypedef int First, {middle}, Last,\n  read;\nread due;");
            check_documentation(&[(path, &source, None)]);
        }
        check_documentation(&[(
            path,
            "/// Shared.\ntypedef int First, Middle[\n/// Size.\n3],\n  read;\nread due;",
            Some("Shared."),
        )]);
    }
}

#[test]
fn documentation_in_middle_aliases_of_recovered_callbacks() {
    let source = "/// Shared.\ntypedef auto (*First)(int n) -> decltype(n), (*\n  /// Middle only.\n  Middle)(int n) -> decltype(n),\n  (*read)(int n) -> decltype(n);\nusing Handler = read;";
    check_documentation(&[("x.cpp", source, None)]);
}

#[test]
fn documentation_inside_c_and_cpp_pointer_declarators() {
    for path in ["x.c", "x.cpp"] {
        for (prefix, suffix, usage) in [
            (
                "const int*",
                "read, *other;",
                "const int *due(void) { return read; }",
            ),
            ("int *", "read(void);", "int *due(void) { return read(); }"),
            (
                "int * const",
                "*read;",
                "int *const *due(void) { return read; }",
            ),
            (
                "int other, *",
                "read = 0;",
                "int *due(void) { return read; }",
            ),
            ("typedef int (*", "read)(void);", "read callback;"),
            (
                "extern int (*",
                "read)[3];",
                "int due(void) { return (*read)[0]; }",
            ),
        ] {
            for (gap, expected) in [
                ("\n  /** Nearest. */\n", Some("Nearest.")),
                ("\n  /// Nearest.\n", Some("Nearest.")),
                ("\n\n", None),
                ("\n  /// Detached.\n\n", None),
                (" // Trailing.\n", None),
            ] {
                let source = format!("/// Outer.\n{prefix}{gap}  {suffix}\n{usage}");
                check_documentation(&[(path, &source, expected)]);
            }
        }
    }
}

#[test]
fn documentation_between_return_type_and_function_name() {
    for path in ["x.c", "x.cpp"] {
        for ty in ["int", "int *", "int **"] {
            for (gap, expected) in [
                ("\n", Some("Outer.")),
                ("\n\n", None),
                ("\n/** Nearest. */\n", Some("Nearest.")),
                (" // Trailing.\n", None),
            ] {
                let source = format!(
                    "/// Outer.\n{ty}{gap}read(void) {{ return 0; }}\n{ty} due(void) {{ return read(); }}"
                );
                check_documentation(&[(path, &source, expected)]);
            }
        }
    }
}

#[test]
fn documentation_at_nested_cpp_declarators() {
    check_documentation(&[
        (
            "x.cpp",
            "int n;\n/// Outer.\nint &\n/// Near.\nread = n;\nint due() { return read; }",
            Some("Near."),
        ),
        (
            "x.cpp",
            "/// Outer.\ntemplate<class T>\n[[nodiscard]]\nT *\n/// Near.\nread(T *p) { return p; }\nint *due(int *p) { return read(p); }",
            Some("Near."),
        ),
        (
            "x.cpp",
            "struct Bill {\n  /// Outer.\n  int *\n\n  read;\n  int *due() { return read; }\n};",
            None,
        ),
    ]);
}

#[test]
fn documentation_never_reuses_the_outer_comment_at_the_declarator_limit() {
    let comments = "/// Near.\n".repeat(65);
    let source =
        format!("int n;\n/// Outer.\nint &\n{comments}read = n;\nint due() {{ return read; }}");
    check_documentation(&[("x.cpp", &source, None)]);
}

#[test]
fn documentation_shared_after_a_wrapped_pointer() {
    for path in ["x.c", "x.cpp"] {
        for (gap, expected) in [
            ("\n", Some("Outer.")),
            ("\n\n", None),
            ("\n  /// Nearest.\n", Some("Nearest.")),
        ] {
            let source = format!(
                "/// Outer.\nconst int *{gap}  first, *read;\nconst int *due(void) {{ return read; }}"
            );
            check_documentation(&[(path, &source, expected)]);
        }
    }
}

#[test]
fn documentation_on_grouped_cpp_fields_and_callback_typedefs() {
    check_documentation(&[
        (
            "x.cpp",
            "struct Bill {\n  /// Before tax.\n  int subtotal,\n    /// With tax.\n    read;\n  int due() { return read; }\n};",
            Some("With tax."),
        ),
        (
            "x.cpp",
            "/// Before tax.\ntypedef auto (*Subtotal)(int x) -> decltype(x),\n  /// With tax.\n  (*read)(int y) -> decltype(y);\nusing Handler = read;",
            Some("With tax."),
        ),
    ]);
}

#[test]
fn documentation_on_wrapped_callback_aliases() {
    for (gap, expected) in [
        ("\n", Some("Callbacks.")),
        ("\n\n", None),
        ("\n    /// Nearest.\n", Some("Nearest.")),
        ("\n    /// Detached.\n\n", None),
        (" // trailing\n", None),
        (
            "\n    /// Only for the middle alias.\n    (*Middle)(int n) -> decltype(n),\n",
            None,
        ),
    ] {
        let source = format!(
            "struct Reader {{\n  long value;\n  /// Callbacks.\n  typedef auto (*First)(double value) -> decltype(double{{value}}),{gap}    (*read)(int value) -> decltype(value);\n  using Handler = read;\n}};"
        );
        check_documentation(&[("x.cpp", &source, expected)]);
        let symbols =
            Grammar::header_symbols(&source, Instant::now() + Duration::from_secs(5)).unwrap();
        let mut index = Index::default();
        index.insert("x.h".into(), symbols.into(), false);
        let Answer::Jump { target, .. } = lookup(&index, "x.h", &source, "read") else {
            panic!("unresolved callback in {source}");
        };
        assert_eq!(target.documentation, expected, "{source}");
    }
}

#[test]
fn documentation_between_exported_class_decorators() {
    for path in ["x.ts", "x.tsx", "x.js", "x.jsx"] {
        for (gap, expected) in [
            ("", Some("Outer.")),
            ("\n", None),
            ("/** Nearest. */\n", Some("Nearest.")),
            ("// Nearest.\n", Some("Nearest.")),
            ("// Detached.\n\n", None),
        ] {
            let source = format!(
                "/** Outer. */\nexport default @first\n{gap}@second\nclass read {{}}\nconst amount = new read();"
            );
            check_documentation(&[(path, &source, expected)]);
        }
    }
}

// A long doc comment shows its first lines. One too long to read to its
// start shows nothing rather than its middle.
#[test]
fn documentation_starts_at_the_first_line_of_a_long_comment() {
    for (path, head, marker, item) in [
        ("x.rs", "", "///", "fn read() {}"),
        ("x.go", "package x\n", "//", "func read() {}"),
        ("x.c", "", "///", "int read(void);"),
        ("x.js", "", "//", "function read() {}"),
        ("x.ts", "", "//", "function read() {}"),
        ("x.py", "", "#", "def read(): pass"),
    ] {
        for (lines, shown) in [(65, true), (200, true), (1100, false)] {
            let comment: String = (0..lines)
                .map(|i| format!("{marker} line {i} x\n"))
                .collect();
            let source = format!("{head}{comment}{item}");
            let mut index = Index::default();
            add(&mut index, path, &source, false);
            let Answer::Jump { target, .. } = lookup(&index, path, &source, "read") else {
                panic!("unresolved {path}");
            };
            let start = target
                .documentation
                .map(|d| d.starts_with("line 0 x line 1 x "));
            assert_eq!(start, shown.then_some(true), "{path} {lines}");
        }
    }
    // An ordinary Rust run above a doc comment is not part of it.
    let ordinary: String = (0..100).map(|i| format!("// note {i}\n")).collect();
    check_documentation(&[(
        "x.rs",
        &format!("{ordinary}/// Reads.\nfn read() {{}}"),
        Some("Reads."),
    )]);
}

fn check_documentation(cases: &[(&str, &str, Option<&str>)]) {
    for &(path, source, expected) in cases {
        let mut index = Index::default();
        add(&mut index, path, source, false);
        let Answer::Jump { target, .. } = lookup(&index, path, source, "read") else {
            panic!("unresolved {path} {source}");
        };
        assert_eq!(target.documentation, expected, "{path} {source}");
    }
}

#[test]
fn documentation_on_go_group_members() {
    check_documentation(&[
        (
            "x.go",
            "package x\n// Group.\nconst (\n first = 1\n // Reads.\n read = 2\n)",
            Some("Reads."),
        ),
        (
            "x.go",
            "package x\nvar (\n // Reads.\n read = 1\n)",
            Some("Reads."),
        ),
        (
            "x.go",
            "package x\n// Group.\ntype (\n // Reads.\n read struct{}\n)",
            Some("Reads."),
        ),
        ("x.go", "package x\n// Group.\nconst (\n read = 1\n)", None),
        (
            "x.go",
            "package x\n// Reads.\nconst read = 1",
            Some("Reads."),
        ),
    ]);
}

#[test]
fn documentation_on_first_python_definition() {
    check_documentation(&[
        (
            "x.py",
            "class A:\n    # Reads.\n    def read(self): pass",
            Some("Reads."),
        ),
        (
            "x.py",
            "class A:\n    # Reads.\n    @staticmethod\n    def read(): pass",
            Some("Reads."),
        ),
        (
            "x.py",
            "def outer():\n    # Reads.\n    def read(): pass\n    read()",
            Some("Reads."),
        ),
        (
            "x.py",
            "# Class.\nclass A: # unrelated\n    def read(self): pass",
            None,
        ),
        (
            "x.py",
            "class A:\n# unrelated\n    def read(self): pass",
            None,
        ),
        (
            "x.py",
            "class A:\n    # Detached.\n\n    def read(self): pass",
            None,
        ),
        (
            "x.py",
            "class A:\n    # Old.\n    def read(self): 'Reads.'",
            Some("Reads."),
        ),
    ]);
}

#[test]
fn documentation_excludes_license_continuations() {
    check_documentation(&[
        (
            "x.ts",
            "// Licensed under the Apache License, Version 2.0\n\
             //\n\
             // Unless required by applicable law or agreed to in writing, software\n\
             // distributed under the License is distributed on an AS IS BASIS,\n\
             // WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.\n\
             // See the License for the specific language governing permissions and\n\
             // limitations under the License.\n\
             // Reads.\n\
             export function read() {}",
            Some("Reads."),
        ),
        (
            "x.py",
            "# Copyright 2025 Acme\n\
             # Licensed under the Apache License, Version 2.0 (the \"License\");\n\
             # you may not use this file except in compliance with the License.\n\
             def read(): pass",
            None,
        ),
        (
            "x.js",
            "// Permission is hereby granted, free of charge, to any person obtaining a copy\n\
             // of this software and associated documentation files\n\
             function read() {}",
            None,
        ),
        (
            "x.py",
            "# Licensed under the Apache License, Version 2.0\n\
             # you may not use this file except in compliance with the License.\n\
             # Reads.\n\
             def read(): pass",
            Some("Reads."),
        ),
        (
            "x.rs",
            "// Licensed under the Apache License, Version 2.0\n\
             // Some license terms.\n\
             /// Reads.\n\
             fn read() {}",
            Some("Reads."),
        ),
    ]);
}

#[test]
fn documentation_preserves_go_descriptions() {
    check_documentation(&[
        (
            "x.go",
            "package x\n// CopyrightText contains the attribution.\ntype read string",
            Some("CopyrightText contains the attribution."),
        ),
        (
            "x.go",
            "package x\n// Copyright returns the notice.\nfunc read() {}",
            Some("Copyright returns the notice."),
        ),
        (
            "x.go",
            "package x\n// Reads.\n//nolint:errcheck\nfunc read() {}",
            Some("Reads."),
        ),
        ("x.go", "package x\n//nolint\nfunc read() {}", None),
    ]);
}

#[test]
fn documentation_recognizes_language_specific_markers() {
    check_documentation(&[
        (
            "x.cpp",
            "//! Reads.\nint read() {return 1;}",
            Some("Reads."),
        ),
        ("x.c", "/*! Reads. */\nint read(void);", Some("Reads.")),
        ("x.rs", "/*! Module. */\nfn read() {}", None),
        (
            "x.rs",
            "/// Reads.\n// Implementation.\nfn read() {}",
            Some("Reads."),
        ),
        (
            "x.rs",
            "/// Reads.\n#[inline]\n// Implementation.\nfn read() {}",
            Some("Reads."),
        ),
        (
            "x.rs",
            "/// Reads.\n// Implementation.\n#[inline]\n/// More.\nfn read() {}",
            Some("Reads. More."),
        ),
    ]);
}

#[test]
fn documentation_prefers_rust_outer_docs_over_ordinary_blocks_and_lines() {
    check_documentation(&[
        (
            "x.rs",
            "/// Reads.\n#[inline]\n/* Cache. */\npub fn read() {}",
            Some("Reads."),
        ),
        (
            "x.rs",
            "/** Reads. */\n// Cache.\nfn read() {}",
            Some("Reads."),
        ),
        (
            "x.rs",
            "#[doc = \"Reads.\"]\n/* Cache. */\n/** More. */\n/// Still more.\nfn read() {}",
            Some("Reads. More. Still more."),
        ),
        (
            "x.rs",
            "/// Detached.\n\n/* Cache. */\nfn read() {}",
            Some("Cache."),
        ),
        (
            "x.rs",
            "fn other() {} /** Trailing. */\n/* Cache. */\nfn read() {}",
            Some("Cache."),
        ),
        (
            "x.rs",
            "/*! Module. */\n/* Cache. */\nfn read() {}",
            Some("Cache."),
        ),
    ]);
}

#[test]
fn documentation_skips_preserved_banners() {
    check_documentation(&[
        (
            "x.js",
            "/*! Copyright (c) Example Inc. */\nexport function read() {}",
            None,
        ),
        (
            "x.ts",
            "/*! Library v2\n * Copyright (c) Example Inc.\n * MIT */\nexport function read() {}",
            None,
        ),
        (
            "x.js",
            "/*! Copyright (c) Example Inc. */\n/** Reads. */\nfunction read() {}",
            Some("Reads."),
        ),
    ]);
}

#[test]
fn documentation_skips_gpl_closing_paragraph() {
    let notice = "# This program is free software: you can redistribute it and/or modify\n\
                  # it under the terms of the GNU General Public License.\n\
                  #\n\
                  # You should have received a copy of the GNU General Public License\n\
                  # along with this program. If not, see <https://www.gnu.org/licenses/>.\n";
    check_documentation(&[
        ("x.py", &format!("{notice}def read(): pass"), None),
        (
            "x.py",
            &format!("{notice}# Reads.\ndef read(): pass"),
            Some("Reads."),
        ),
    ]);
}

#[test]
fn documentation_recognizes_directives_in_their_language() {
    check_documentation(&[
        (
            "x.ts",
            "/** Type: identifier of a customer. */\nexport type read = number;",
            Some("Type: identifier of a customer."),
        ),
        (
            "x.js",
            "/** Type: payment amount in cents. */\nexport function read() {}",
            Some("Type: payment amount in cents."),
        ),
        (
            "x.js",
            "// type: amount\nfunction read() {}",
            Some("type: amount"),
        ),
        (
            "x.py",
            "# Type: the input format.\ndef read(): pass",
            Some("Type: the input format."),
        ),
        (
            "x.py",
            "# Reads.\n# type: ignore\ndef read(): pass",
            Some("Reads."),
        ),
        (
            "x.go",
            "package x\n// Reads.\n//line tax.go:20\nfunc read() {}",
            Some("Reads."),
        ),
        (
            "x.go",
            "package x\n// line totals\nfunc read() {}",
            Some("line totals"),
        ),
    ]);
}

#[test]
fn documentation_skips_prettier_ignore_without_bridging_blank_lines() {
    check_documentation(&[
        (
            "x.js",
            "/** Totals the invoice. */\n// prettier-ignore\nexport function read() {}",
            Some("Totals the invoice."),
        ),
        ("x.ts", "// prettier-ignore\nfunction read() {}", None),
        (
            "x.js",
            "/** Detached. */\n\n// prettier-ignore\nfunction read() {}",
            None,
        ),
        (
            "x.js",
            "/** Reads. */\n// prettier-ignore\n\nfunction read() {}",
            None,
        ),
        (
            "x.js",
            "// prettier-ignore is a comment directive.\nfunction read() {}",
            Some("prettier-ignore is a comment directive."),
        ),
    ]);
}

#[test]
fn documentation_skips_typescript_triple_slash_directives() {
    check_documentation(&[
        (
            "x.ts",
            "/// <reference types=\"node\" />\nexport function read() {}",
            None,
        ),
        (
            "x.tsx",
            "/// <reference path='lib.ts'/>\n/// Reads.\nfunction read() {}",
            Some("Reads."),
        ),
        (
            "x.ts",
            "/// <amd-module name='lib' />\nfunction read() {}",
            None,
        ),
        (
            "x.ts",
            "/// <reference> describes the source.\nfunction read() {}",
            Some("<reference> describes the source."),
        ),
        (
            "x.ts",
            "/// <summary>Reads.</summary>\nfunction read() {}",
            Some("<summary>Reads.</summary>"),
        ),
    ]);
}

#[test]
fn documentation_skips_embedded_preserved_notices() {
    check_documentation(&[
        (
            "x.js",
            "/*! MyLib v2.5.1 | (c) 2026 Example | MIT License */\nexport function read() {}",
            None,
        ),
        (
            "x.ts",
            "/*! Library | © 2025 Example */\nfunction read() {}",
            None,
        ),
        (
            "x.js",
            "/*! License returns the license name. */\nfunction read() {}",
            Some("License returns the license name."),
        ),
        (
            "x.js",
            "/*! Copyright returns the owner. */\nfunction read() {}",
            Some("Copyright returns the owner."),
        ),
    ]);
}

#[test]
fn documentation_prefers_rust_raw_doc_literals() {
    check_documentation(&[
        (
            "x.rs",
            "#[doc = r\"Totals the invoice.\"]\n// Fast path only.\nfn read() {}",
            Some("Totals the invoice."),
        ),
        (
            "x.rs",
            "#[doc = r#\"Résumé 🦀\nfor \"items\".\"#]\n// Cache.\nfn read() {}",
            Some("Résumé 🦀 for \"items\"."),
        ),
        (
            "x.rs",
            "#[doc = r###\"A \"## delimiter.\"###]\n/// More.\nfn read() {}",
            Some("A \"## delimiter. More."),
        ),
        (
            "x.rs",
            "#[doc = include_str!(r#\"guide.md\"#)]\n// Cache.\nfn read() {}",
            Some("Cache."),
        ),
    ]);
}

#[test]
fn documentation_distinguishes_preserved_banners_from_descriptions() {
    check_documentation(&[
        (
            "x.ts",
            "/*! Library | ©2026 Example */\nfunction read() {}",
            None,
        ),
        (
            "x.js",
            "/*! Library v3.7.1 | (c) Example and contributors | example.org/license */\nfunction read() {}",
            None,
        ),
        (
            "x.tsx",
            "/*! Widget v2.5.1 | MIT License */\nfunction read() {}",
            None,
        ),
        (
            "x.js",
            "/*! Widget v2.5.1 | MIT License */\n// Reads.\nfunction read() {}",
            Some("Reads."),
        ),
        (
            "x.js",
            "/** Reads the MIT License for v2.5.1. */\nfunction read() {}",
            Some("Reads the MIT License for v2.5.1."),
        ),
        (
            "x.cpp",
            "/*! Reads v2.5.1 | MIT License */\nvoid read() {}",
            Some("Reads v2.5.1 | MIT License"),
        ),
    ]);
}

#[test]
fn documentation_recognizes_reference_targets_after_modifiers() {
    check_documentation(&[
        (
            "x.ts",
            "/// <reference preserve='true' types='node' />\nfunction read() {}",
            None,
        ),
        (
            "x.tsx",
            "/** Reads. */\n/// <reference resolution-mode=\"import\" types='node' />\nfunction read() {}",
            Some("Reads."),
        ),
        (
            "x.ts",
            "/// <reference preserve='true' path = './lib.ts' />\n// Reads.\nfunction read() {}",
            Some("Reads."),
        ),
        (
            "x.tsx",
            "/// <reference title=\"types='node'\" />\nfunction read() {}",
            Some("<reference title=\"types='node'\" />"),
        ),
        (
            "x.tsx",
            "/// <Widget types='node' />\nfunction read() {}",
            Some("<Widget types='node' />"),
        ),
    ]);
}

#[test]
fn documentation_skips_block_directives_within_an_attached_group() {
    check_documentation(&[
        (
            "x.js",
            "/** Reads. */\n/* prettier-ignore */\nfunction read() {}",
            Some("Reads."),
        ),
        (
            "x.tsx",
            "/** Reads. */\n/* eslint-disable-next-line */\nfunction read() {}",
            Some("Reads."),
        ),
        (
            "x.js",
            "/** Detached. */\n\n/* prettier-ignore */\nfunction read() {}",
            None,
        ),
        (
            "x.ts",
            "/** Detached. */\n/* eslint-disable-next-line */\n\nfunction read() {}",
            None,
        ),
        (
            "x.js",
            "/** Older. */\n/* prettier-ignore */\n// Reads.\nfunction read() {}",
            Some("Reads."),
        ),
    ]);
}

#[test]
fn documentation_prefers_explicit_rust_docs_across_header_notes() {
    check_documentation(&[
        (
            "x.rs",
            "#[doc = r#\"Reads.\"#]\n// SPDX-License-Identifier: MIT\n// implementation\nfn read() {}",
            Some("Reads."),
        ),
        (
            "x.rs",
            "/// Reads.\n// Generated by build.rs\n// implementation\nfn read() {}",
            Some("Reads."),
        ),
        (
            "x.rs",
            "/** Reads. */\n/* SPDX-License-Identifier: MIT */\n/* implementation */\nfn read() {}",
            Some("Reads."),
        ),
        (
            "x.rs",
            "#[doc = \"Reads.\"]\n/* Generated by build.rs */\n// implementation\nfn read() {}",
            Some("Reads."),
        ),
        (
            "x.rs",
            "/// Detached.\n\n// Generated by build.rs\n// implementation\nfn read() {}",
            Some("implementation"),
        ),
        (
            "x.rs",
            "// Older.\n// SPDX-License-Identifier: MIT\nfn read() {}",
            None,
        ),
        (
            "x.rs",
            "/* Older. */\n/* Generated by build.rs */\nfn read() {}",
            None,
        ),
        (
            "x.rs",
            "// Permission is hereby granted, free of charge\n// to anyone obtaining a copy\nfn read() {}",
            None,
        ),
        (
            "x.rs",
            "/** SPDX-License-Identifier: MIT */\nfn read() {}",
            None,
        ),
    ]);
}

#[test]
fn documentation_keeps_explicit_generated_descriptions() {
    check_documentation(&[
        (
            "x.rs",
            "/// Generated by the invoice builder.\nfn read() {}",
            Some("Generated by the invoice builder."),
        ),
        (
            "x.js",
            "/** Generated by the invoice builder. */\nfunction read() {}",
            Some("Generated by the invoice builder."),
        ),
        ("x.rs", "// Generated by build.rs\nfn read() {}", None),
        (
            "x.js",
            "/** Generated by tooling. DO NOT EDIT. */\nfunction read() {}",
            None,
        ),
    ]);
}

#[test]
fn documentation_stops_at_generated_file_notices() {
    check_documentation(&[
        (
            "x.js",
            "// Automatically generated invoices are read-only.\nfunction read() {}",
            Some("Automatically generated invoices are read-only."),
        ),
        (
            "x.js",
            "// Generated files are stored here.\nfunction read() {}",
            Some("Generated files are stored here."),
        ),
        (
            "x.js",
            "// This file is automatically generated. Do not edit.\n// Calculates the invoice.\nfunction read() {}",
            Some("Calculates the invoice."),
        ),
        (
            "x.py",
            "# This file is auto-generated. DO NOT EDIT.\n# Reads.\ndef read(): pass",
            Some("Reads."),
        ),
        (
            "x.ts",
            "// Automatically generated by the schema compiler\n// DO NOT EDIT!\n// Reads.\nfunction read() {}",
            Some("Reads."),
        ),
        (
            "x.js",
            "/** Generated by protoc.\n * DO NOT EDIT. */\nfunction read() {}",
            None,
        ),
        (
            "x.rs",
            "/// Reads.\n// This file was generated by bindgen.\n// Implementation.\nfn read() {}",
            Some("Reads."),
        ),
        (
            "x.js",
            "// Reads automatically generated files.\nfunction read() {}",
            Some("Reads automatically generated files."),
        ),
    ]);
}

#[test]
fn documentation_keeps_short_generated_descriptions() {
    check_documentation(&[
        (
            "x.js",
            "/** Generated by the invoice builder */\nfunction read() {}",
            Some("Generated by the invoice builder"),
        ),
        (
            "x.rs",
            "/// Generated by the invoice builder\nfn read() {}",
            Some("Generated by the invoice builder"),
        ),
        (
            "x.rs",
            "/// Generated by Builder\nfn read() {}",
            Some("Generated by Builder"),
        ),
    ]);
}

#[test]
fn documentation_separates_license_fields_and_distribution_terms() {
    check_documentation(&[
        (
            "x.js",
            "// Copyright 2025 Example\n// Licensed under the Apache License, Version 2.0.\n// Reads.\nfunction read() {}",
            Some("Reads."),
        ),
        (
            "x.js",
            "/*! Widget v1.2.3 | MIT | https://example.org/widget */\nfunction read() {}",
            None,
        ),
        (
            "x.ts",
            "/*! Widget v1.2.3\n * Apache-2.0\n * https://example.org/widget */\nfunction read() {}",
            None,
        ),
        (
            "x.js",
            "// Copyright (c) 2025 Example\n// Distributed under the MIT License.\n// Reads.\nfunction read() {}",
            Some("Reads."),
        ),
        (
            "x.py",
            "# Copyright 2025 Example\n# Distributed under the Apache License, Version 2.0.\ndef read(): pass",
            None,
        ),
        (
            "x.js",
            "/*! Widget v1.2.3 | License management for users. */\nfunction read() {}",
            Some("Widget v1.2.3 | License management for users."),
        ),
        (
            "x.js",
            "// Distributed under the license manager's control.\nfunction read() {}",
            Some("Distributed under the license manager's control."),
        ),
    ]);
}

#[test]
fn documentation_preserves_generated_subjects_in_prose() {
    check_documentation(&[
        (
            "x.js",
            "/** Generated file names include the order ID. */\nfunction read() {}",
            Some("Generated file names include the order ID."),
        ),
        (
            "x.rs",
            "/// Returns the PDF name.\n/// Generated file names include the order ID.\n/// Always lowercase.\nfn read() {}",
            Some(
                "Returns the PDF name. Generated file names include the order ID. Always lowercase.",
            ),
        ),
        (
            "x.ts",
            "// Generated code uses this helper\nfunction read() {}",
            Some("Generated code uses this helper"),
        ),
        (
            "x.js",
            "/** Code generated here uses UTF-8. */\nfunction read() {}",
            Some("Code generated here uses UTF-8."),
        ),
    ]);
}

#[test]
fn documentation_skips_javascript_file_pragmas() {
    check_documentation(&[
        (
            "x.tsx",
            "/** @jsxImportSource preact */\nexport function read() {}",
            None,
        ),
        ("x.js", "/* @flow */\nfunction read() {}", None),
        (
            "x.jsx",
            "/** Reads data. */\n// @flow strict\nfunction read() {}",
            Some("Reads data."),
        ),
        ("x.ts", "// @format\nfunction read() {}", None),
        (
            "x.js",
            "/** @formatDate formats the date. */\nfunction read() {}",
            Some("@formatDate formats the date."),
        ),
        (
            "x.tsx",
            "/** Reads the @jsxImportSource option. */\nfunction read() {}",
            Some("Reads the @jsxImportSource option."),
        ),
        ("x.py", "# @format\ndef read(): pass", Some("@format")),
    ]);
}

#[test]
fn documentation_trims_source_metadata_only_with_a_generator_notice() {
    check_documentation(&[
        (
            "x.py",
            "# Code generated by protoc. DO NOT EDIT.\n# source: bill.proto\ndef read(): pass",
            None,
        ),
        (
            "x.js",
            "// Code generated by protoc. DO NOT EDIT.\n// source: bill.proto\n// Reads a bill.\nfunction read() {}",
            Some("Reads a bill."),
        ),
        (
            "x.js",
            "// source: bill.proto\nfunction read() {}",
            Some("source: bill.proto"),
        ),
        (
            "x.py",
            "# Generated by protoc. DO NOT EDIT.\n# source: Check the invoice for a date.\ndef read(): pass",
            Some("source: Check the invoice for a date."),
        ),
        (
            "x.py",
            "# Generated by protoc.\n# Reads the field.\n# source: bill.proto\ndef read(): pass",
            Some("Reads the field. source: bill.proto"),
        ),
    ]);
}

#[test]
fn documentation_stops_at_csharp_generated_file_headers() {
    check_documentation(&[
        ("x.cs", "// <auto-generated />\npublic class read {}", None),
        (
            "x.cs",
            "// <auto-generated/>\n// Reads a ledger.\npublic class read {}",
            Some("Reads a ledger."),
        ),
        (
            "x.cs",
            "// -----\n// <auto-generated>\n// Made by a tool.\n// </auto-generated>\n// -----\npublic class read {}",
            None,
        ),
        (
            "x.cs",
            "// <autogenerated>\n// </autogenerated>\n// =====\n// Reads.\n// -----\n// More.\npublic class read {}",
            Some("Reads. ----- More."),
        ),
        (
            "x.cs",
            "/*\n * -----\n * <auto-generated>\n * Made by a tool.\n * </auto-generated>\n * -----\n */\npublic class read {}",
            None,
        ),
        (
            "x.cs",
            "/* <AUTO-GENERATED /> */\n// ----\n// Reads a ledger.\npublic class read {}",
            Some("Reads a ledger."),
        ),
        (
            "x.cs",
            "// <auto-generated />\n/// <summary>Reads a ledger.</summary>\npublic class read {}",
            Some("<summary>Reads a ledger.</summary>"),
        ),
        (
            "x.cs",
            "/// Detects <auto-generated/> markers.\npublic class read {}",
            Some("Detects <auto-generated/> markers."),
        ),
        (
            "x.cs",
            "/// <auto-generated-example>One.</auto-generated-example>\npublic class read {}",
            Some("<auto-generated-example>One.</auto-generated-example>"),
        ),
    ]);
}

#[test]
fn documentation_distinguishes_edit_warnings_from_instructions() {
    check_documentation(&[
        (
            "x.js",
            "/* Do not edit this file. */\nfunction read() {}",
            None,
        ),
        ("x.ts", "/*\n * DO NOT EDIT\n */\nfunction read() {}", None),
        (
            "x.c",
            "/* Don't edit by hand! */\nint read(void) { return 1; }",
            None,
        ),
        ("x.rs", "/* DO NOT EDIT */\nfn read() {}", None),
        (
            "x.rs",
            "/// Reads the saved copy.\n/* Do not edit manually! */\nfn read() {}",
            Some("Reads the saved copy."),
        ),
        (
            "x.js",
            "/* Do not edit this file name in place. */\nfunction read() {}",
            Some("Do not edit this file name in place."),
        ),
        (
            "x.ts",
            "// Do not edit this file name in place.\nfunction read() {}",
            Some("Do not edit this file name in place."),
        ),
    ]);
}

#[test]
fn documentation_recognizes_generated_file_statements_and_tags() {
    check_documentation(&[
        (
            "x.py",
            "# This is a generated file. Do not edit.\n# Compute the fee.\ndef read(): pass",
            Some("Compute the fee."),
        ),
        (
            "x.js",
            "// This is an automatically generated file.\n// Compute the fee.\nfunction read() {}",
            Some("Compute the fee."),
        ),
        (
            "x.ts",
            "/** @generated by protoc. DO NOT EDIT. */\nfunction read() {}",
            None,
        ),
        (
            "x.js",
            "/** Generated by protoc.\n * Do not edit manually! */\nfunction read() {}",
            None,
        ),
        (
            "x.js",
            "// This is a generated file. Do not edit.\n// Compute the fee.\nfunction read() {}",
            Some("Compute the fee."),
        ),
        (
            "x.ts",
            "// This file was auto-generated.\n// Don't edit by hand!\n// Reads.\nfunction read() {}",
            Some("Reads."),
        ),
        (
            "x.js",
            "/** This is an automatically generated file by the schema compiler. */\nfunction read() {}",
            None,
        ),
        ("x.js", "/** Generated file. */\nfunction read() {}", None),
        ("x.rs", "/// Generated code by bindgen\nfn read() {}", None),
    ]);
}

#[test]
fn documentation_recognizes_license_statements_in_banner_fields() {
    check_documentation(&[
        (
            "x.ts",
            "/*! Widget v1.0 | Licensed under MIT | https://example.org */\nfunction read() {}",
            None,
        ),
        (
            "x.js",
            "/*! Widget v1.0 | Returns the active license. */\nfunction read() {}",
            Some("Widget v1.0 | Returns the active license."),
        ),
        (
            "x.js",
            "/*! Widget v1.0 | License returns the active license. */\nfunction read() {}",
            Some("Widget v1.0 | License returns the active license."),
        ),
    ]);
}

#[test]
fn documentation_on_recovered_callback_typedefs() {
    for alias in [
        "typedef auto (*read)(int n) -> decltype(n);",
        "typedef auto (Reader::*read)(int n) const noexcept(sizeof(n)>0) -> decltype(n);",
        "typedef auto (*first)(double n) -> decltype(n), (*read)(int n) -> decltype(n);",
        "typedef /* implementation */ auto (*read)(int n) -> decltype(n);",
        "typedef\n    int (*read)(int n) noexcept;",
        "[[maybe_unused]] typedef auto (*read)(int n) -> decltype(n);",
    ] {
        for (gap, expected) in [("", Some("Reads the saved bytes.")), ("\n", None)] {
            let source = format!(
                "struct Reader {{\n    /// Reads the saved bytes.\n{gap}    {alias}\n    using Handler = read;\n}};"
            );
            check_documentation(&[("x.cpp", &source, expected)]);
        }
    }
}

#[test]
fn documentation_after_cpp_attributes() {
    for (declaration, usage) in [
        ("int read() { return 1; }", "int use() { return read(); }"),
        (
            "typedef auto (*read)(int n) -> decltype(n);",
            "using Handler = read;",
        ),
        (
            "typedef /* internal */ auto (*read)(int n) -> decltype(n);",
            "using Handler = read;",
        ),
    ] {
        for (between, expected) in [
            ("/// Reads.\n", Some("Reads.")),
            ("\n", None),
            ("[[maybe_unused]]\n\n", None),
            ("/** Reads. */\n[[maybe_unused]]\n", Some("Reads.")),
            ("", Some("Other.")),
        ] {
            let source = format!("/// Other.\n[[maybe_unused]]\n{between}{declaration}\n{usage}");
            let mut index = Index::default();
            add(&mut index, "x.cpp", &source, false);
            let Answer::Jump { target, .. } = lookup(&index, "x.cpp", &source, "read") else {
                panic!("unresolved {source}");
            };
            assert_eq!(target.span.line, 3 + between.lines().count() as u32);
            assert_eq!(
                target.span.columns[0],
                declaration.find("read").unwrap() as u32 + 1
            );
            assert_eq!(target.documentation, expected, "{source}");
        }
    }
}

#[test]
fn documentation_after_bsd_banner() {
    let banner = "// Copyright 2026 The Chromium Authors\n// Use of this source code is governed by a BSD-style license that can be\n// found in the LICENSE file.";
    check_documentation(&[
        ("x.ts", &format!("{banner}\nfunction read() {{}}"), None),
        (
            "x.ts",
            &format!("{banner}\n// Reads.\nfunction read() {{}}"),
            Some("Reads."),
        ),
        (
            "x.cpp",
            "// Use of this source code is governed by a BSD-style\n// license that can be found in the LICENSE file.\n// Reads.\nint read() { return 1; }",
            Some("Reads."),
        ),
        (
            "x.js",
            "/*\n * Helpers\n * Copyright (c) 2026 Example\n * Licensed under MIT\n */\nfunction read() {}",
            None,
        ),
    ]);
}

#[test]
fn documentation_across_coverage_directives() {
    for path in ["x.js", "x.jsx", "x.ts", "x.tsx"] {
        check_documentation(&[
            (
                path,
                "/** Reads. */\n/* istanbul ignore next */\nfunction read() {}",
                Some("Reads."),
            ),
            (
                path,
                "/** Reads. */\n/* c8 ignore next */\nfunction read() {}",
                Some("Reads."),
            ),
            (
                path,
                "// c8 ignore next skips a line.\nfunction read() {}",
                Some("c8 ignore next skips a line."),
            ),
        ]);
    }
}

#[test]
fn documentation_across_python_tool_directives() {
    for marker in [
        "fmt: off",
        "fmt: on",
        "ruff: noqa",
        "ruff: noqa: F401",
        "mypy: ignore-errors",
        "pylint: disable=missing-function-docstring",
    ] {
        check_documentation(&[
            ("x.py", &format!("# {marker}\ndef read(): pass"), None),
            (
                "x.py",
                &format!("# Reads.\n# {marker}\ndef read(): pass"),
                Some("Reads."),
            ),
            (
                "x.py",
                &format!("# {marker} is supported.\ndef read(): pass"),
                Some(&format!("{marker} is supported.")),
            ),
        ]);
    }
}

#[test]
fn documentation_after_nested_cpp_attributes() {
    for (prefix, body) in [
        (
            "/// Outer.\ntemplate<class T>",
            "int read(T x) { return int(x); }\nint result = read(3);",
        ),
        (
            "struct Receipt {\n/// Outer.",
            "int read() const { return 1; }\nint amount() const { return read(); } };",
        ),
    ] {
        for (gap, expected) in [
            ("", Some("Outer.")),
            ("\n", None),
            ("/// Reads.\n", Some("Reads.")),
            ("/** Reads. */\n", Some("Reads.")),
            ("/// Reads.\n\n", None),
        ] {
            let source = format!("{prefix}\n[[nodiscard]]\n{gap}{body}");
            check_documentation(&[("x.cpp", &source, expected)]);
        }
    }
}

#[test]
fn documentation_across_constrained_template_headers() {
    for attribute in ["", "[[nodiscard]]\n"] {
        for (before, after, expected) in [
            (" ", " ", Some("Outer.")),
            ("\n", "\n", Some("Outer.")),
            ("\n/// Nearest.\n", "\n", Some("Nearest.")),
            ("\n\n", "\n", None),
            ("\n", "\n\n", None),
            ("\n/// Earlier.\n", "\n/// Nearest.\n", Some("Nearest.")),
        ] {
            let source = format!(
                "/// Outer.\ntemplate<class T>{before}requires (sizeof(T) > 0){after}\
                 {attribute}int read(T x) {{ return int(x); }}\nint result = read(3);"
            );
            check_documentation(&[("x.cpp", &source, expected)]);
        }
    }
}

fn reference(answer: Answer<'_>) -> Option<&'static str> {
    match answer {
        Answer::Outside { reference, .. } => reference,
        _ => None,
    }
}

#[test]
fn bundled_references_keep_the_existing_index_capacity() {
    // One more word per occurrence makes every large repository reach the
    // limit on the size of an index sooner.
    let mut index = Index::default();
    add(&mut index, "calls.py", &"sum([])\n".repeat(4096), false);
    let symbols = index.symbols("calls.py").unwrap();
    assert_eq!(symbols.len(), 4096);
    let bytes = symbols.estimated_bytes();
    assert!(bytes <= 512 + 4096 * 104, "{bytes} bytes");
}

#[test]
fn bundled_catalog_is_reachable_through_both_navigation_paths() {
    // Keep this inventory independent of the catalog. Losing an entry
    // must fail even if the resolver and viewer agree on the smaller set.
    for (family, extensions, names) in [
        (
            "python",
            "py",
            "abs aiter all anext any ascii bin bool breakpoint bytearray bytes callable chr classmethod compile complex delattr dict dir divmod enumerate eval exec filter float format frozenset getattr globals hasattr hash help hex id input int isinstance issubclass iter len list locals map max memoryview min next object oct open ord pow print property range repr reversed round set setattr slice sorted staticmethod str sum super tuple type vars zip __import__ AttributeError BaseException BaseExceptionGroup Exception KeyError TypeError ValueError",
        ),
        (
            "rust",
            "rs",
            "u8 u16 u32 u64 u128 usize i8 i16 i32 i64 i128 isize str bool char f32 f64",
        ),
        (
            "go",
            "go",
            "any bool byte comparable complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr append cap clear close complex copy delete imag len make max min new panic print println real recover nil iota",
        ),
        (
            "js",
            "js jsx ts tsx",
            "Array ArrayBuffer BigInt Boolean Date Error Function JSON Map Math Number Object Promise Proxy RangeError ReferenceError Reflect RegExp Set String Symbol SyntaxError TypeError WeakMap WeakSet",
        ),
    ] {
        for extension in extensions.split_whitespace() {
            let path = format!("sample.{extension}");
            for name in names.split_whitespace() {
                let code = match family {
                    "go" if name == "iota" => "package example\nconst (\n A = iota\n B\n)\n".into(),
                    "go" => format!("package example\nvar _ = {name}\n"),
                    "rust" => format!("type T = &'static {name};"),
                    "js" => format!("const value = {name};"),
                    _ => format!("value = {name}"),
                };
                let mut index = Index::default();
                add(&mut index, &path, &code, false);
                let key = format!("{family}.{name}");
                assert_eq!(
                    reference(lookup(&index, &path, &code, name)),
                    Some(key.as_str()),
                    "{code}"
                );
                let keys = index
                    .links(&path)
                    .filter_map(|l| reference(l.answer))
                    .collect::<Vec<_>>();
                assert_eq!(keys, [key], "{code}");
            }
        }
    }
}

#[test]
fn rust_string_method_links_and_lookups_agree() {
    for code in [
        "fn width(text: &str) -> usize { text.chars().count() }",
        "fn f<'a>(雪: &'a mut str) { (雪)\r\n .chars(/* all */)\n .count(); }",
        "fn f(value: String) { (value.chars()).count(); }",
        "fn f(input: &String) { input.chars().count(); }",
        "fn f() { let s: &str = read(); s.chars().count(); }",
        r#"fn f() { let word = "🍐"; word.chars().count(); }"#,
        r##"fn f() { r#"text"#.chars().count(); }"##,
        r#"fn f() { "café".chars().count(); }"#,
        "fn f() { let length = |s: &str| s.chars().count(); }",
    ] {
        let mut index = Index::default();
        add(&mut index, "labels.rs", code, false);
        let keys = |index: &Index| {
            index
                .links("labels.rs")
                .filter_map(|l| reference(l.answer))
                .filter(|key| key.contains("::"))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            keys(&index),
            ["rust.str::chars", "rust.Iterator::count"],
            "{code}"
        );
        for (name, key) in [
            ("chars", "rust.str::chars"),
            ("count", "rust.Iterator::count"),
        ] {
            assert_eq!(
                reference(lookup(&index, "labels.rs", code, name)),
                Some(key),
                "{code}"
            );
        }
        index.incomplete = true;
        assert!(keys(&index).is_empty(), "{code}");
        assert!(reference(lookup(&index, "labels.rs", code, "count")).is_none());
    }
}

#[test]
fn rust_string_methods_respect_a_type_alias_on_the_inner_attribute_line() {
    for header in [
        "#! [allow(non_camel_case_types)]",
        "#!/* comment */[allow(non_camel_case_types)]",
    ] {
        let code =
            format!("{header} type str = support::Ticket;\nfn f(s: &str) {{ s.chars().count(); }}");
        let mut index = Index::default();
        add(&mut index, "receipt.rs", &code, false);
        for method in ["chars", "count"] {
            assert_eq!(reference(lookup(&index, "receipt.rs", &code, method)), None);
        }
        assert!(
            index
                .links("receipt.rs")
                .all(|l| reference(l.answer).is_none())
        );
    }
}

#[test]
fn rust_string_methods_keep_snapshot_candidates_on_each_side() {
    let code = "fn f(word: &str) { word.chars().count(); }";
    let symbols = std::sync::Arc::new(
        Grammar::Rust
            .symbols(code, Instant::now() + Duration::from_secs(5))
            .unwrap(),
    );
    let mut head = Index::default();
    head.insert("a.rs".into(), symbols.clone(), false);
    for name in ["chars", "count"] {
        let mut base = Index::default();
        base.insert("a.rs".into(), symbols.clone(), false);
        add(
            &mut base,
            "other.rs",
            &format!("impl Other {{ fn {name}(&self) {{}} }}"),
            true,
        );
        assert!(matches!(lookup(&base, "a.rs", code, name),
            Answer::Matches {badge: Badge::BestMatches, targets, ..} if targets[0].path == "other.rs"));
        assert!(
            base.links("a.rs")
                .any(|l| matches!(l.answer, Answer::Candidates { .. }))
        );
        assert_eq!(reference(lookup(&base, "a.rs", code, "count")), None);
        assert_eq!(
            reference(lookup(&base, "a.rs", code, "chars")).is_some(),
            name == "count"
        );
    }
    assert_eq!(
        reference(lookup(&head, "a.rs", code, "count")),
        Some("rust.Iterator::count")
    );
}

#[test]
fn rust_string_methods_combine_only_the_callers_of_an_included_file() {
    let code = "fn width(s: &str) -> usize { s.chars().count() }";
    let mut index = Index::default();
    add(&mut index, "receipt.rs", code, false);
    add(&mut index, "other/receipt.rs", code, false);
    add(
        &mut index,
        "main.rs",
        r#"use shop::Tally; include!("middle.rs");"#,
        false,
    );
    add(&mut index, "middle.rs", r#"include!("receipt.rs");"#, false);
    add(&mut index, "lib.rs", r#"include!("receipt.rs");"#, false);
    finish_includes(
        &mut index,
        &["main.rs", "middle.rs", "lib.rs", "receipt.rs"],
    );
    // An extension can compete with count but not the inherent method on &str.
    for (path, count) in [("receipt.rs", false), ("other/receipt.rs", true)] {
        assert_eq!(
            reference(lookup(&index, path, code, "chars")),
            Some("rust.str::chars")
        );
        assert_eq!(
            reference(lookup(&index, path, code, "count")).is_some(),
            count
        );
        assert!(matches!(
            lookup(&index, path, code, "s.chars"),
            Answer::Jump {
                badge: Badge::Scoped,
                ..
            }
        ));
    }
}

fn finish_includes(index: &mut Index, files: &[&str]) {
    let mut includes = RustIncludes::default();
    for &path in files {
        includes.record(path, path, index.symbols(path).unwrap(), |name| {
            files.iter().copied().find(|&p| p == name)
        });
    }
    index.finish_rust_imports(false, |_| true, includes);
}

#[test]
fn rust_string_methods_share_included_items_only_in_their_lexical_scope() {
    let receipt = "fn width(s: &str) -> usize { s.chars().count() }";
    let source = format!(
        r#"mod changed {{ include!("shared.rs"); {receipt} include!("bindings.rs"); }}
           mod ordinary {{ include!("shared.rs"); {receipt} }}
           fn outer() {{ {{ include!("bindings.rs"); {receipt} }} {receipt} }}
           {receipt}
           mod outer {{ include!("bindings.rs"); mod inner {{ {receipt} }} }}"#
    );
    for order in [
        ["caller.rs", "bindings.rs", "shared.rs", "cycle.rs"],
        ["cycle.rs", "shared.rs", "bindings.rs", "caller.rs"],
    ] {
        let mut index = Index::default();
        add(&mut index, "caller.rs", &source, false);
        add(&mut index, "shared.rs", "fn shared() {}", false);
        add(&mut index, "bindings.rs", r#"include!("cycle.rs");"#, false);
        add(
            &mut index,
            "cycle.rs",
            r#"include!("bindings.rs"); use shop::{support::{Ticket as r#str}};"#,
            false,
        );
        finish_includes(&mut index, &order);
        let links: Vec<_> = index
            .links("caller.rs")
            .filter_map(|l| reference(l.answer).map(|key| (l.span.line, key)))
            .filter(|(_, key)| key.contains("::"))
            .collect();
        assert_eq!(
            links,
            [2, 3, 4, 5]
                .into_iter()
                .flat_map(|line| [(line, "rust.str::chars"), (line, "rust.Iterator::count")])
                .collect::<Vec<_>>()
        );
        for (i, line) in source.lines().enumerate() {
            for (at, _) in line.match_indices("s.chars") {
                assert!(matches!(
                    index.lookup("caller.rs", i as u32 + 1, at as u32 + 1),
                    Answer::Jump {
                        badge: Badge::Scoped,
                        ..
                    }
                ));
            }
        }
    }
}

#[test]
fn rust_string_methods_share_a_trait_before_or_after_the_call() {
    for binding in [
        "use shop::fmt::{Write as _};",
        "trait Tally { fn r#count(self) -> usize; }",
    ] {
        let code = "fn f(s: &str) { s.chars().count(); }";
        let mut index = Index::default();
        add(&mut index, "bindings.rs", binding, false);
        add(&mut index, "receipt.rs", code, false);
        add(
            &mut index,
            "caller.rs",
            r#"include!("receipt.rs"); include!("bindings.rs");"#,
            false,
        );
        finish_includes(&mut index, &["bindings.rs", "receipt.rs", "caller.rs"]);
        assert_eq!(
            reference(lookup(&index, "receipt.rs", code, "chars")),
            Some("rust.str::chars")
        );
        assert_eq!(reference(lookup(&index, "receipt.rs", code, "count")), None);
    }
}

#[test]
fn rust_string_methods_check_the_library_import_root() {
    for root in ["core", "std", "alloc"] {
        for declaration in [
            format!("extern crate foreign as {root};"),
            format!("mod {root};"),
            format!("mod {root} {{ pub use foreign::Extension; }}"),
        ] {
            check_reference_sites(
                "sample.rs",
                &format!(
                    "{declaration} use {root}::Extension;\n\
                     fn owned(s: String) {{ s.~chars().~count(); }}\n\
                     fn mutable(s: &mut str) {{ s.~chars().~count(); }}\n\
                     fn slice(s: &str) {{ s.@chars().~count(); }}"
                ),
            );
        }
    }
    check_reference_sites(
        "sample.rs",
        "mod core; use std::fmt::Write; fn f(s: String) { s.@chars().@count(); }",
    );
    check_reference_sites(
        "sample.rs",
        "mod core; fn f(s: String) { { use core::Extension as _; s.~chars().~count(); } s.@chars().@count(); }",
    );
}

#[test]
fn rust_string_methods_check_external_crate_aliases_on_each_side() {
    for root in ["core", "std", "alloc"] {
        let code = format!(
            "use {root}::fmt::Write;\nfn width(s: String) -> usize {{ s.chars().count() }}"
        );
        let symbols = std::sync::Arc::new(
            Grammar::Rust
                .symbols(&code, Instant::now() + Duration::from_secs(5))
                .unwrap(),
        );
        for first in [false, true] {
            let side = |declaration: &str| {
                let mut index = Index::default();
                if first {
                    index.insert("receipt.rs".into(), symbols.clone(), false);
                }
                let (path, module) = if first {
                    // Even when the module name is too long for navigation,
                    // its source still shares the declaring crate's aliases.
                    (
                        "bin/main.rs",
                        format!("#[path = \"../receipt.rs\"] mod {};", "m".repeat(513)),
                    )
                } else {
                    ("main.rs", "mod receipt;".to_owned())
                };
                add(&mut index, path, &format!("{declaration} {module}"), true);
                if !first {
                    index.insert("receipt.rs".into(), symbols.clone(), false);
                }
                index
            };
            let base = side("");
            for alias in [
                format!("extern crate foreign as {root};"),
                format!("pub extern crate self as r#{root};"),
                format!("use self::foreign as {root};"),
                format!("pub use self::{{foreign as r#{root}}};"),
                format!("use foreign::{{nested::{{r#{root}}}}};"),
                format!("use foreign::{root}::{{self}};"),
                "use foreign::*;".to_owned(),
            ] {
                let head = side(&alias);
                for (method, key) in [
                    ("chars", "rust.str::chars"),
                    ("count", "rust.Iterator::count"),
                ] {
                    for (index, expected) in [(&head, None), (&base, Some(key))] {
                        let col = code.lines().nth(1).unwrap().find(method).unwrap() as u32 + 1;
                        let link = index
                            .links("receipt.rs")
                            .find(|l| l.span.line == 2 && l.span.columns[0] == col)
                            .unwrap();
                        assert_eq!(reference(link.answer), expected, "{alias} {method}");
                        assert_eq!(
                            reference(lookup(index, "receipt.rs", &code, method)),
                            expected
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn rust_string_methods_recognize_raw_crate_modules() {
    for declaration in ["mod r#core;", "mod r#core { pub mod fmt {} }"] {
        let code = "use core::fmt::Write; fn f(s: String) { s.chars().count(); }";
        let mut index = Index::default();
        add(&mut index, "src/receipt.rs", code, false);
        add(
            &mut index,
            "src/main.rs",
            &format!("{declaration} mod receipt;"),
            false,
        );
        for name in ["chars", "count"] {
            assert_eq!(
                reference(lookup(&index, "src/receipt.rs", code, name)),
                None
            );
        }
    }
}

#[test]
fn rust_string_methods_ignore_unrelated_imports_in_a_parent_file() {
    for declaration in [
        "fn f() { use self::foreign as core; }",
        "fn f() { use foreign::*; }",
        "mod nested { pub use foreign as core; }",
        "use core::fmt::Write;",
        "use foreign::core as other;",
        "use foreign::core::{Unrelated};",
        "extern crate core;",
    ] {
        let code = "use core::fmt::Write; fn f(s: String) { s.chars().count(); }";
        let mut index = Index::default();
        add(
            &mut index,
            "src/main.rs",
            &format!("{declaration} mod receipt;"),
            false,
        );
        add(&mut index, "src/receipt.rs", code, false);
        for name in ["chars", "count"] {
            assert!(
                reference(lookup(&index, "src/receipt.rs", code, name)).is_some(),
                "{declaration}"
            );
        }
    }
}

#[test]
fn rust_string_methods_in_standalone_files_do_not_share_extern_crates() {
    let code = "use std::fmt::Write; fn width(s: String) { s.chars().count(); }";
    let mut index = Index::default();
    add(
        &mut index,
        "one.rs",
        "extern crate foreign as std; fn main() {}",
        false,
    );
    add(&mut index, "two.rs", code, false);
    assert_eq!(
        reference(lookup(&index, "two.rs", code, "chars")),
        Some("rust.str::chars")
    );
    assert_eq!(
        reference(lookup(&index, "two.rs", code, "count")),
        Some("rust.Iterator::count")
    );
}

#[test]
fn rust_string_methods_check_shadow_spellings_over_the_identifier_limit() {
    for (name, shadow) in [
        ("K".repeat(171), "K".repeat(171)),
        ("é".repeat(171), "e\u{301}".repeat(171)),
        ("x".repeat(511), format!("r#{}", "x".repeat(511))),
    ] {
        assert_eq!(shadow.len(), 513);
        check_reference_sites(
            "sample.rs",
            &format!(
                "fn f({name}: &str, safe: &str) {{ let {shadow} = foreign::Other; \
                 {name}.~chars().~count(); safe.@chars().@count(); }}"
            ),
        );
    }
}

#[test]
fn rust_string_methods_check_canonically_equivalent_receiver_names() {
    for (first, second) in [
        ("café", "cafe\u{301}"),
        ("K", "K"),
        ("é", "e\u{341}"),
        ("e\u{341}", "e\u{301}"),
        ("각", "\u{1100}\u{1161}\u{11a8}"),
    ] {
        for (param, local) in [(first, second), (second, first)] {
            check_reference_sites(
                "sample.rs",
                &format!(
                    "fn f({param}: &str, safe: &str) {{ let {local} = foreign::Other; \
                     {param}.~chars().~count(); safe.@chars().@count(); }}"
                ),
            );
            check_reference_sites(
                "sample.rs",
                &format!("fn f({param}: &str) {{ {param}.@chars().@count(); }}"),
            );
        }
    }
}

#[test]
fn rust_string_methods_require_a_clear_receiver_and_call() {
    for code in [
        "fn f(s: &str) { s.~chars; s.~count(); chars(); ~count(); }",
        "fn f(s: &str) { s.~chars(1).~count(); s.@chars().~count(1); }",
        "fn f(s: &str) { s.bytes().~count(); s.@chars().rev().~count(); }",
        "fn f(s: &str) { (s.~chars)().~count(); other.s.~chars().~count(); }",
        "fn f(s: &str) { s:: ~chars().~count(); read(s).~chars().~count(); }",
        "fn f(s: &str) { let s = other; s.~chars().~count(); }",
        "fn f(s: &str) { { let s = other; s.~chars().~count(); } s.@chars().@count(); }",
        "fn f(s: &str) { let s = s.@chars().@count(); s.~chars().~count(); }",
        "fn f(s: &str) { let f = |s| s.~chars().~count(); s.@chars().@count(); }",
        "fn f(s: &str) { if let Some(s) = data { s.~chars().~count(); } s.@chars().@count(); }",
        "fn f(s: &str) { match x { Some(s) => s.~chars().~count(), _ => s.@chars().@count() }; }",
        "fn f(s: &str) { for s in items { s.~chars().~count(); } s.@chars().@count(); }",
        "fn f(s: &str) { fn inner() { s.~chars().~count(); } s.@chars().@count(); }",
        "fn f(s: &str) { let r#s = item; s.~chars().~count(); }",
        "fn f(r#s: &str) { let s = item; r#s.~chars().~count(); }",
        "fn f(S: &str) { if let Some(S) = data { S.~chars().~count(); } }",
        r#"fn f(s: Other) { #[cfg(any())] /* off */ let s = ""; s.~chars().~count(); }"#,
        "fn f(s: &str) { let chars = local; s.~chars().~count(); }",
        "fn f(s: &str, count: F) { s.@chars().~count(); }",
        "fn f(s: &str) { use foo::bar as chars; s.~chars().~count(); }",
        "use foo::count; fn f(s: &str) { s.@chars().~count(); }",
        "use foo::Iterator; fn f(s: &str) { s.@chars().~count(); }",
        "use foreign::Extension; fn f(s: String) { s.~chars().~count(); }",
        "use foreign::Extension as _; fn f(s: &mut str) { s.~chars().~count(); }",
        "use ext::{group::{Extra as _}}; fn f(s: &str) { s.@chars().~count(); }",
        "fn f(s: String) { { use ext::Extra; s.~chars().~count(); } s.@chars().@count(); }",
        "use std::fmt::Write; fn f(s: String) { s.@chars().@count(); }",
        "#![no_implicit_prelude] fn f(s: &str) { s.@chars().~count(); }",
        "use foo::*; fn f(s: &str) { s.~chars().~count(); }",
        "use foo::Thing as str; fn f(s: &str) { s.~chars().~count(); }",
        "use foo::{bar::{Thing as String}}; fn f(s: String) { s.~chars().~count(); }",
        "type str = Custom; fn f(s: &str) { s.~chars().~count(); }",
        "struct String; fn f(s: String) { s.~chars().~count(); }",
        "fn f<str>(s: &str) { s.~chars().~count(); }",
        "fn f<String>(s: String) { s.~chars().~count(); }",
        "fn f(s: &custom::str) { s.~chars().~count(); }",
        "fn f(s: custom::String) { s.~chars().~count(); }",
        "fn f(s: &T) { s.~chars().~count(); }",
        "fn f() { let s: Other = \"test\"; s.~chars().~count(); }",
        r#"fn f() { b"bytes".~chars().~count(); br"raw".~chars().~count(); c"abc".~chars().~count(); }"#,
        "fn f(s: &str) { s.~chars().~count(); let = }",
    ] {
        check_reference_sites("sample.rs", code);
    }
}

#[test]
fn references_follow_bindings_and_snapshot_completeness() {
    let code = "import statistics as s\nfrom statistics import (mean as avg, median as mid)\nprint(s.mean(xs), s.median(xs), avg(xs), mid(xs), sum(xs))";
    let mut index = Index::default();
    add(&mut index, "sample.py", code, false);
    let keys = |index: &Index| {
        index
            .links("sample.py")
            .filter_map(|l| reference(l.answer))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        keys(&index),
        [
            "python.print",
            "statistics.mean",
            "statistics.median",
            "statistics.mean",
            "statistics.median",
            "python.sum"
        ]
    );
    let alias = "from statistics import median as mean\nmean(xs)";
    add(&mut index, "alias.py", alias, false);
    assert_eq!(
        reference(lookup(&index, "alias.py", alias, "mean")),
        Some("statistics.median")
    );
    index.incomplete = true;
    assert!(keys(&index).is_empty());
    index.incomplete = false;
    add(
        &mut index,
        "src/statistics/__init__.py",
        "from .other import mean, median",
        false,
    );
    assert_eq!(keys(&index), ["python.print", "python.sum"]);

    for (path, code, name) in [
        (
            "x.py",
            "import statistics as s\ndef f(s): return s.mean(xs)",
            "mean",
        ),
        (
            "x.py",
            "from statistics import mean as avg\nfrom vendor import avg\navg(xs)",
            "avg",
        ),
        (
            "x.py",
            "from vendor import avg\nfrom statistics import mean as avg\navg(xs)",
            "avg",
        ),
        (
            "x.py",
            "if cond:\n import statistics as s\ns.mean(xs)",
            "mean",
        ),
        (
            "x.py",
            "from .statistics import median\nmedian(xs)",
            "median",
        ),
        (
            "x.py",
            "import statistics\nstatistics.mean = custom\nstatistics.mean(xs)",
            "mean",
        ),
        (
            "x.py",
            "from statistics import mean\nmean = custom\nmean(xs)",
            "mean",
        ),
        ("x.py", "from other import *\nsum(xs)", "sum"),
        ("x.py", "import item as sum\nsum(xs)", "sum"),
        ("x.py", "from .item import total as sum\nsum(xs)", "sum"),
        ("x.py", "from other import sum\nsum(xs)", "sum"),
        ("x.py", "def run(sum): return sum(xs)", "sum"),
        (
            "x.py",
            "def run(x):\n match x:\n  case {'action': sum}: return sum(xs)",
            "sum",
        ),
        ("x.py", "if (sum := factory()): sum(xs)", "sum"),
        (
            "x.py",
            "def f(v):\n match v:\n  case [*sum]: return sum([])",
            "sum",
        ),
        (
            "x.py",
            "def f(v):\n match v:\n  case [] as sum: return sum([])",
            "sum",
        ),
        ("x.py", "import statistics as s\ndel s\ns.mean([])", "mean"),
        ("x.ts", "type X = Other.Map<number>", "Map"),
        (
            "x.js",
            "import {X as /* local */ Map} from './lib'; new Map()",
            "Map",
        ),
        ("x.js", "Map = other; new Map()", "Map"),
        (
            "x.rs",
            "use crate::{custom::{Item as u32}}; type X = u32;",
            "u32",
        ),
        (
            "x.py",
            "def f(v):\n match v:\n  case Callback(function=sum): return sum([])",
            "sum",
        ),
        ("x.py", "call(sum=5)", "sum"),
        ("x.py", "table.sum(xs)", "sum"),
        ("x.py", "obj.statistics.mean(xs)", "mean"),
        ("x.py", "def f(:\n sum(xs)", "sum"),
        (
            "x.ts",
            "import {Widget as Map} from './lib'; new Map();",
            "Map",
        ),
        ("x.js", "function f(JSON) { return JSON.parse(x) }", "JSON"),
        ("x.tsx", "table.Map()", "Map"),
        (
            "x.go",
            "package example\nfunc f(len func()) { len() }",
            "len",
        ),
        (
            "x.rs",
            "use custom::Number as u32; type Count = u32;",
            "u32",
        ),
    ] {
        let mut index = Index::default();
        add(&mut index, path, code, false);
        assert_eq!(reference(lookup(&index, path, code, name)), None, "{code}");
    }
}

#[test]
fn reference_dotted_import_binds_only_the_package_without_an_alias() {
    let mut index = Index::default();
    for path in ["pkg/__init__.py", "pkg/sub.py"] {
        add(&mut index, path, "def total(): return 1", false);
    }
    let code = "import pkg.sub\npkg.total()";
    add(&mut index, "main.py", code, false);
    assert!(
        matches!(lookup(&index, "main.py", code, "total"), Answer::Matches { targets, .. } if targets.len() == 2)
    );
    let nested = "import pkg.sub\npkg.sub.total()";
    add(&mut index, "nested.py", nested, false);
    assert!(
        matches!(lookup(&index, "nested.py", nested, "total"), Answer::Jump { target, .. } if target.path == "pkg/sub.py")
    );
    let code = "import pkg.sub as pkg\npkg.total()";
    add(&mut index, "alias.py", code, false);
    assert!(
        matches!(lookup(&index, "alias.py", code, "total"), Answer::Jump { target, .. } if target.path == "pkg/sub.py")
    );
    for (code, name) in [
        ("import sum.sub\nsum(xs)", "sum"),
        ("import statistics.mean\nstatistics.mean(xs)", "mean"),
        (
            "import statistics.mean as m\nimport statistics\nstatistics.mean(xs)",
            "mean",
        ),
        (
            "import statistics\nimport statistics.mean\nstatistics.mean(xs)",
            "mean",
        ),
    ] {
        let mut index = Index::default();
        add(&mut index, "x.py", code, false);
        assert_eq!(
            reference(lookup(&index, "x.py", code, name)),
            None,
            "{code}"
        );
    }
}

#[test]
fn reference_augmented_assignment_reads_the_existing_binding() {
    let mut index = Index::default();
    add(
        &mut index,
        "x.py",
        "def count(total):\n total += 1\n return total",
        false,
    );
    for (line, column) in [(2, 2), (3, 9)] {
        assert!(
            matches!(index.lookup("x.py", line, column), Answer::Jump { target, .. } if target.span.line == 1)
        );
    }
    let Answer::Matches { targets, .. } = index.references("x.py", 1, 11, 0) else {
        panic!()
    };
    assert_eq!(
        targets.iter().map(|t| t.span.line).collect::<Vec<_>>(),
        [2, 3]
    );
    for code in [
        "def f():\n (sum) += 1\n return sum",
        "def f():\n sum += 1\n return sum",
        "from statistics import mean as sum\nsum += 1\nsum(xs)",
    ] {
        let mut index = Index::default();
        add(&mut index, "x.py", code, false);
        assert!(
            index.links("x.py").all(|l| reference(l.answer).is_none()),
            "{code}"
        );
    }
}

#[test]
fn reference_type_bindings_shadow_only_their_own_scope() {
    for (path, code, expected) in [
        (
            "x.py",
            "def f():\n type format = str\n x: format = 'abc'\nformat(x)",
            vec!["python.str", "python.format"],
        ),
        (
            "x.py",
            "def reduce[sum](items: list[sum]) -> sum: return items[0]\nsum(xs)",
            vec!["python.list", "python.sum"],
        ),
        (
            "x.py",
            "class C[sum: int]:\n x: sum\nsum(xs)",
            vec!["python.int", "python.sum"],
        ),
        (
            "x.py",
            "type A[sum] = list[sum]\nsum(xs)",
            vec!["python.list", "python.sum"],
        ),
        (
            "x.py",
            "def f[* sum](args: tuple[*sum]): pass\nsum(xs)",
            vec!["python.tuple", "python.sum"],
        ),
        (
            "x.py",
            "from statistics import mean as avg\ndef f[avg](v: avg) -> avg: return v\navg(xs)",
            vec!["statistics.mean"],
        ),
        (
            "x.go",
            "package p\ntype Box[T any] struct { x T }\nfunc (b Box[bool]) Get() bool { return b.x }\nvar x bool\n",
            vec!["go.any", "go.bool"],
        ),
        (
            "x.go",
            "package p\nfunc show[any interface{ String() string }](x any) string {return x.String()}\nvar x any\n",
            vec!["go.string", "go.string", "go.any"],
        ),
        (
            "x.go",
            "package p\ntype Pair[len, cap any] struct { a len; b cap }\nvar n = len(xs)\n",
            vec!["go.any", "go.len"],
        ),
    ] {
        let mut index = Index::default();
        add(&mut index, path, code, false);
        assert_eq!(
            index
                .links(path)
                .filter_map(|l| reference(l.answer))
                .collect::<Vec<_>>(),
            expected,
            "{code}"
        );
    }
}

#[test]
fn reference_statistics_member_writes_include_with_and_unpacking() {
    for write in [
        "with thing() as st.mean: pass",
        "with thing() as (x, [st.mean, y]): pass",
        "st.mean += other",
        "[x for st.mean in xs]",
    ] {
        let code = format!(
            "import statistics as st\nimport statistics as other\n{write}\nother.mean(xs)\nst.median(xs)"
        );
        let mut index = Index::default();
        add(&mut index, "x.py", &code, false);
        assert_eq!(
            index
                .links("x.py")
                .filter_map(|l| reference(l.answer))
                .collect::<Vec<_>>(),
            ["statistics.median"],
            "{code}"
        );
    }
}

// A tilde marks a local or uncertain name, an at sign a known catalog entry.
fn check_reference_sites(path: &str, marked: &str) {
    let mut index = Index::default();
    add(&mut index, path, &marked.replace(['~', '@'], ""), false);
    for (row, line) in marked.lines().enumerate() {
        let mut column = 1;
        for part in line.split_inclusive(['~', '@']) {
            if let Some(prefix) = part.strip_suffix(['~', '@']) {
                column += prefix.chars().count() as u32;
                let answer = index.lookup(path, row as u32 + 1, column);
                assert_eq!(
                    reference(answer).is_some(),
                    part.ends_with('@'),
                    "{path}: {line} at {column}"
                );
            }
        }
    }
}

#[test]
fn reference_go_case_bindings() {
    check_reference_sites(
        "x.go",
        r#"package p
func f(x any, ch chan int, channels []chan int) {
 switch ~len := x.(type) {
 case int: println(~len)
 default: func(){ println(~len) }()
 }
 switch ~error := x.(type) {
 case @error, string: println(~error)
 case @error: println(~error)
 default: println(~error)
 }
 select {
 case ~len := <-channels[@len(ch)]: println(~len)
 case ~error, ~cap := <-ch: println(~error, ~cap, @len(ch))
 default: println(@cap(ch))
 }
 println(@len(ch))
 var _ @error
}
"#,
    );
}

// A type switch variable has one definition per case.
#[test]
fn go_type_switch_variable_is_used_in_every_case() {
    let mut index = Index::default();
    add(
        &mut index,
        "x.go",
        "package p\nfunc f(x any) {\n switch v := x.(type) {\n case int:\n  use(v)\n case string:\n  use(v)\n }\n}\n",
        false,
    );
    let Answer::Matches { targets, .. } = index.references("x.go", 3, 9, 0) else {
        panic!()
    };
    assert_eq!(
        targets.iter().map(|t| t.span.line).collect::<Vec<_>>(),
        [5, 7]
    );
}

// Go's blank identifier declares nothing, so it has no uses to list.
#[test]
fn go_blank_identifier_has_no_uses() {
    let mut index = Index::default();
    add(
        &mut index,
        "x.go",
        "package p\nfunc f() {\n a, _ := g()\n a, _ = g()\n _ = a\n}\n",
        false,
    );
    for (line, column) in [(3, 5), (4, 5), (5, 2)] {
        assert!(matches!(
            index.references("x.go", line, column, 0),
            Answer::None
        ));
    }
}

#[test]
fn reference_js_loop_assignments() {
    for path in ["x.js", "x.jsx", "x.ts", "x.tsx"] {
        scoped_uses(
            path,
            "function f(Map) { for (§Map of items) new §Map(); }",
            &[(1, 12), (1, 12)],
        );
        for code in [
            "async function f(xs) { for await ([~Map] of xs) use(~Map, @Set); }",
            "for (~Map of [class Local {}]) { new ~Map(); } new ~Map(); new @Set();",
            "for (~Map in items) { use(~Map, @Math); }",
            "for ({Set: [~Map], [@Math.max(1,2)]: x, y = @Array} of items) { use(~Map, @Set); }",
            "for ({~Map, ...~Set} of items) { use(~Map, ~Set, @Math); }",
            "for (obj[@Map.name] of items) { new @Map(); }",
            "for (const Map of items) { new ~Map(); } new @Map();",
            "function f(Map) { for (Map of items) new ~Map(); } new @Map();",
        ] {
            check_reference_sites(path, code);
        }
    }
}

#[test]
fn reference_typescript_namespaces() {
    for path in ["x.ts", "x.tsx"] {
        for code in [
            "export namespace ~Math { export function twice(x:number){return 2*x} } export const value = ~Math.twice(7); new @Map();",
            "namespace ~Map { export const x = 1 } use(~Map.x, @Math);",
            "declare namespace ~Set { const x: number } use(~Set.x, @Math);",
            "namespace Outer { export namespace ~Map {} use(~Map); } new @Map();",
            "namespace Outer.Map { export const item = ~Map; } new @Map();",
            "export namespace ~Map.Inner {} use(~Map.Inner, @Set);",
        ] {
            check_reference_sites(path, code);
        }
    }
}

#[test]
fn reference_reopened_typescript_namespaces() {
    for path in ["x.ts", "x.tsx"] {
        for code in [
            "export namespace Toolkit { export namespace Math { export const twice = (n:number) => 2*n } }
             export namespace Toolkit { export const total = ~Math.twice(21) }
             export const max = @Math.max(1,2);",
            "namespace A { export const read = () => ~Math(1) }
             namespace A { export function Math(n:number) { return n } } use(@Math);",
            "namespace A.B { export class Map {} export enum Set { first } }
             namespace A { export namespace B { use(new ~Map(), ~Set.first) } }
             namespace C.B { use(new @Map(), new @Set()) }",
            "namespace A { export namespace B { export type Math = number; export interface Set {} } }
             namespace A.B { type Pair = [~Math, ~Set] } use(@Math, @Set);",
            "namespace A.Map { export const x = 1 }
             namespace A { use(~Map.x); export const Math = 2 }
             namespace A.B { use(~Math) } use(@Map, @Math);",
            "namespace A { export abstract class Map {} export const { value: Math } = source; }
             namespace A { type Key = ~Map; use(~Math) } use(@Map, @Math);",
            "namespace A { export function f(Math: number) { return Math } export const obj = { Map: 1 } }
             namespace A { use(@Math, @Map) }",
            "namespace A { namespace Math {} const Map = 1; }
             namespace A { use(@Math, @Map) }",
            "namespace A { namespace B { export const Math = 1 } }
             namespace A { namespace B { use(@Math) } }",
        ] {
            check_reference_sites(path, code);
        }
    }
}

#[test]
fn reference_ambient_namespace_exports() {
    for path in ["x.ts", "x.tsx"] {
        for code in [
            "export declare namespace Toolkit { const Math: { twice(n: number): number } }
             export namespace Toolkit { export const run = () => ~Math.twice(1) }
             export const y = @Math.max(1, 2);",
            "export declare namespace Toolkit { function Math(n: number): number }
             export namespace Toolkit { export const run = ~Math(1) }
             export const y = @Math.max(1, 2);",
            "export declare namespace Toolkit { class Math { static twice(n: number): number } }
             export namespace Toolkit { export const run = ~Math.twice(1) }
             export const y = @Math.max(1, 2);",
        ] {
            check_reference_sites(path, code);
        }
    }
}

#[test]
fn reference_nested_ambient_namespace_exports() {
    for path in ["x.ts", "x.tsx"] {
        for code in [
            "export declare namespace Toolkit { namespace Math { function twice(n: number): number } }
             export namespace Toolkit { export const run = ~Math.twice(1) }
             export const y = @Math.max(1, 2);",
            "export declare namespace A { namespace B { const Math: { n: number } } }
             export namespace A.B { export const x = ~Math.n }
             export namespace A.C { export const y = @Math.max(1, 2) }",
            "export declare namespace A.B { namespace C { const Math: { n: number } } }
             export namespace A { export namespace B.C { export const x = ~Math.n } }
             export const y = @Math.max(1, 2);",
        ] {
            check_reference_sites(path, code);
        }
    }
}

#[test]
fn reference_explicit_ambient_namespace_exports() {
    for path in ["x.ts", "x.tsx"] {
        for code in [
            "export declare namespace A { const Math: number; export { Math } }
             export namespace A { export const x = ~Math }
             export const y = @Math.max(1, 2);",
            "export declare namespace A { const Math: number; export { Math as Set } }
             export namespace A { export const x = ~Set + @Math.max(1, 2) }",
            "export declare namespace A { namespace Math { const n: number } export {} }
             export namespace A { export const x = @Math.max(1, 2) }",
            "export declare namespace A { const Math: number; export const n: number }
             export namespace A { export const x = ~Math }",
            "export namespace A { declare const Math: number }
             export namespace A { export const x = @Math.max(1, 2) }",
        ] {
            check_reference_sites(path, code);
        }
    }
}

#[test]
fn reference_export_aliases_leave_globals_in_scope() {
    for path in ["x.js", "x.jsx", "x.ts", "x.tsx"] {
        check_reference_sites(
            path,
            "const own = { twice: n => n + n };
             export { own as ~Math };
             export const y = @Math.max(1, 2);",
        );
        check_reference_sites(
            path,
            "export { own as ~Map, ~Set } from './tools';
             export default [new @Map(), new @Set()];",
        );
    }
}

#[test]
fn reference_namespace_reexports_leave_globals_in_scope() {
    for path in ["x.js", "x.jsx", "x.ts", "x.tsx"] {
        check_reference_sites(
            path,
            "export * as ~Math from './tools';
             export const y = @Math.max(1, 2);",
        );
    }
}

#[test]
fn reference_typescript_global_namespace_alias() {
    check_reference_sites(
        "tools.d.ts",
        "export as namespace /* public name */ ~Math;
         export function twice(n: number): number;
         export const max: typeof @Math;",
    );
    check_reference_sites("tools.ts", "export = @Math;");
}

#[test]
fn documentation_layout_keeps_the_plain_lookup_and_limits_each_excerpt() {
    for (path, source) in [
        (
            "read.rs",
            "/// First.\n///\n/// ```\n///   read(1,  2)\n/// ```\nfn read() {}",
        ),
        (
            "read.js",
            "/** First.\n *\n * ```\n *   read(1,  2)\n * ```\n */\nfunction read() {}",
        ),
        (
            "read.py",
            "def read():\n    \"\"\"First.\n\n    ```\n      read(1,  2)\n    ```\n    \"\"\"\nread()",
        ),
    ] {
        let mut index = Index::default();
        add(&mut index, path, source, false);
        let Answer::Jump { target, .. } = lookup(&index, path, source, "read") else {
            panic!("{path}");
        };
        assert_eq!(target.documentation, Some("First. ``` read(1, 2) ```"));
        assert_eq!(
            target.documentation_lines,
            Some("First.\n\n```\n  read(1,  2)\n```")
        );
    }

    let source = format!("/// A\n///\n/// {}\nfn read() {{}}", "🍐".repeat(320));
    let mut index = Index::default();
    add(&mut index, "read.rs", &source, false);
    let Answer::Jump { target, .. } = lookup(&index, "read.rs", &source, "read") else {
        panic!("missing definition");
    };
    assert_eq!(
        target.documentation.unwrap(),
        format!("A {}…", "🍐".repeat(318))
    );
    assert_eq!(
        target.documentation_lines.unwrap(),
        format!("A\n\n{}…", "🍐".repeat(317))
    );
}

#[test]
fn documentation_keeps_operators_inside_block_comments() {
    for (path, declaration, statement) in [
        ("x.c", "void read(int *p) {}", "*p = 0;"),
        ("x.cpp", "void read(int **p) {}", "**p = 0;"),
        ("x.rs", "fn read(counter: &mut i32) {}", "*counter += 1;"),
    ] {
        for margin in ["", " * "] {
            let source = format!(
                "/** Reset.\n{margin}```\n{margin}  {statement}\n{margin}```\n */\n{declaration}"
            );
            let mut index = Index::default();
            add(&mut index, path, &source, false);
            let Answer::Jump { target, .. } = lookup(&index, path, &source, "read") else {
                panic!("{source}");
            };
            assert_eq!(
                target.documentation_lines.unwrap(),
                format!("Reset.\n```\n  {statement}\n```"),
                "{source}"
            );
            assert_eq!(
                target.documentation.unwrap(),
                format!("Reset. ``` {statement} ```")
            );
        }
    }
    check_documentation(&[
        ("x.c", "/**\n *p = 0;\n */\nvoid read() {}", Some("*p = 0;")),
        ("x.c", "/** Detached. */\n\nvoid read() {}", None),
        ("x.c", "/**\n * @license MIT\n */\nvoid read() {}", None),
    ]);
}

fn uses(index: &Index, path: &str, source: &str, name: &str) -> Vec<String> {
    let (before, _) = source.split_once(name).unwrap();
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
    let Answer::Matches { targets, .. } = index.references(path, line, column, 0) else {
        panic!("{path} {name}")
    };
    let mut sites = targets
        .iter()
        .map(|t| format!("{}:{}:{}", t.path, t.span.line, t.span.columns[0]))
        .collect::<Vec<_>>();
    sites.sort();
    sites
}

// Where used follows a renamed import (#324). A parameter and a declaration
// elsewhere spelled like the alias are not uses of the imported declaration.
#[test]
fn references_follow_renamed_imports() {
    let work = "export function Work(){}\nWork()";
    let app = "import {Work as Alias} from './w'\nAlias()\nfunction f(Alias){ return Alias() }";
    let mut index = Index::default();
    add(&mut index, "w.ts", work, false);
    add(&mut index, "a.ts", app, false);
    add(&mut index, "u.ts", "function Alias(){}\nAlias()", false);
    assert_eq!(
        uses(&index, "w.ts", work, "Work"),
        ["a.ts:1:17", "a.ts:1:9", "a.ts:2:1", "w.ts:2:1"]
    );
    // From the alias, the declaration's uses join those spelled like it.
    assert_eq!(
        uses(&index, "a.ts", app, "Alias()"),
        [
            "a.ts:1:17",
            "a.ts:1:9",
            "a.ts:2:1",
            "a.ts:3:27",
            "u.ts:2:1",
            "w.ts:2:1"
        ]
    );
}

// Where used follows a default import under any local name (#313). An
// unrelated declaration spelled like the local name is not a use.
#[test]
fn references_follow_default_imports() {
    let make = "export default function make(){}\nmake()";
    let app = "import build from './make'\nbuild()";
    let mut index = Index::default();
    add(&mut index, "make.ts", make, false);
    add(&mut index, "a.ts", app, false);
    add(&mut index, "u.ts", "function build(){}\nbuild()", false);
    assert_eq!(
        uses(&index, "make.ts", make, "make"),
        ["a.ts:1:8", "a.ts:2:1", "make.ts:2:1"]
    );
    assert_eq!(
        uses(&index, "a.ts", app, "build()"),
        ["a.ts:1:8", "a.ts:2:1", "make.ts:2:1", "u.ts:2:1"]
    );
}

// A renamed import through a barrel file is a use where go to definition
// jumps through the re-export (#313).
#[test]
fn references_follow_renamed_imports_through_a_barrel() {
    let work = "export function work(){}";
    let mut index = Index::default();
    add(&mut index, "lib/work.ts", work, false);
    add(&mut index, "lib/index.ts", "export * from './work';", false);
    add(
        &mut index,
        "a.ts",
        "import {work as task} from './lib'\ntask()",
        false,
    );
    assert_eq!(
        uses(&index, "lib/work.ts", work, "work"),
        ["a.ts:1:17", "a.ts:1:9", "a.ts:2:1"]
    );
}

// A `require` binding under another name is a use of what it requires
// (#314), as `check` is of `ok` here.
#[test]
fn references_follow_renamed_requires() {
    let ok = "function ok(){}\nmodule.exports = ok;";
    let mut index = Index::default();
    add(&mut index, "ok.js", ok, false);
    add(
        &mut index,
        "a.js",
        "const check = require('./ok');\ncheck()",
        false,
    );
    add(&mut index, "u.js", "function check(){}\ncheck()", false);
    assert_eq!(uses(&index, "ok.js", ok, "ok"), ["a.js:2:1", "ok.js:2:18"]);
}

// A chain of re-exports is followed to its end, up to a length no real
// project reaches. A longer chain gives a list, never a jump.
#[test]
fn reexport_chains_have_a_length_limit() {
    for (length, jumps) in [(30, true), (40, false)] {
        let mut index = Index::default();
        add(&mut index, "m0.ts", "export function work() {}", false);
        for i in 1..=length {
            let barrel = format!("export * from './m{}';", i - 1);
            add(&mut index, &format!("m{i}.ts"), &barrel, false);
        }
        let app = format!("import {{ work }} from './m{length}';\nwork();");
        add(&mut index, "app.ts", &app, false);
        let answer = lookup(&index, "app.ts", &app, "work");
        assert_eq!(
            matches!(answer, Answer::Jump { .. }),
            jumps,
            "{length}: {answer:?}"
        );
    }
}

// Where a limit cut short what was read of a module's exports, a lookup
// through it gives a list or nothing, never a jump chosen from the part that
// was read. A long export statement is still read in full.
#[test]
fn cut_export_lists_give_no_jump() {
    let app = "import { x } from './barrel';\nx;";
    let answer = |barrel: &str, far: Option<&str>| {
        let mut index = Index::default();
        add(&mut index, "real.ts", "export const x = 'real';", false);
        add(&mut index, "other.ts", "export const x = 'other';", false);
        if let Some(far) = far {
            add(&mut index, far, "export const w = 'far';", false);
        }
        add(&mut index, "barrel.ts", barrel, false);
        add(&mut index, "app.ts", app, false);
        format!("{:?}", lookup(&index, "app.ts", app, "x"))
    };
    let names = |count: usize, spelling: &str| {
        (0..count)
            .map(|k| format!("{spelling}{k}"))
            .collect::<Vec<_>>()
            .join(",\n")
    };
    let star = "export * from './other';";
    // Past 1,024 entries, the explicit `export { x }` is dropped.
    let many = names(1100, "n");
    let barrel =
        format!("{star}\nexport {{ {many} }} from './many';\nexport {{ x }} from './real';");
    let a = answer(&barrel, None);
    assert!(!a.starts_with("Jump"), "{a}");
    // A module path over 512 bytes.
    let dir = "d".repeat(520);
    let barrel = format!("const w = 'local';\nexport {{ w as x }} from './{dir}/m';\n{star}");
    let a = answer(&barrel, Some(&format!("{dir}/m.ts")));
    assert!(!a.starts_with("Jump"), "{a}");
    // An import over 8 KiB is not read, so the export list that names it
    // cannot be followed, and `export *` does not stand in for it.
    let long = names(600, "a_rather_long_imported_name_");
    let barrel = format!("import {{ {long}, x }} from './real';\nexport {{ x }};\n{star}");
    let a = answer(&barrel, None);
    assert!(!a.starts_with("Jump"), "{a}");
    // An export statement over 8 KiB is read in full.
    let barrel = format!("{star}\nexport {{ {long}, x }} from './real';");
    let a = answer(&barrel, None);
    assert!(a.contains("real.ts") && a.starts_with("Jump"), "{a}");
    // Past 20,000 names gathered through `export *`, the rest are not read.
    let mut index = Index::default();
    let mut barrel = String::new();
    for p in 0..20 {
        let names = names(1024, &format!("p{p}_"));
        add(
            &mut index,
            &format!("p{p}.ts"),
            &format!("export {{ {names} }} from './z';"),
            false,
        );
        barrel.push_str(&format!("export * from './p{p}';\n"));
    }
    add(&mut index, "other.ts", "export const x = 'other';", false);
    add(&mut index, "barrel.ts", &format!("{barrel}{star}"), false);
    add(&mut index, "app.ts", app, false);
    let a = format!("{:?}", lookup(&index, "app.ts", app, "x"));
    assert!(!a.starts_with("Jump"), "{a}");
}

// C# names the declaration in the alias's target path.
#[test]
fn references_follow_csharp_using_aliases() {
    let work = "namespace O {public class Work {}}";
    let mut index = Index::default();
    add(&mut index, "w.cs", work, false);
    let app = "using Alias = O.Work;\nclass A { void R(){new Alias();} }";
    add(&mut index, "a.cs", app, false);
    assert_eq!(
        uses(&index, "w.cs", work, "Work"),
        ["a.cs:1:17", "a.cs:2:24"]
    );
}

// A name that only a trait's associated type declares is not a link through
// another qualifier, as before the associated type was a declaration.
#[test]
fn a_trait_associated_type_alone_does_not_make_a_qualified_name_a_link() {
    let code = "trait Fallible {\n    type Residual;\n}\nfn residual(_: Holder::Residual) {}\n";
    let mut index = Index::default();
    add(&mut index, "a.rs", code, false);
    let link = index
        .links("a.rs")
        .find(|l| l.span.line == 4 && l.span.columns[0] == 24)
        .unwrap();
    assert!(matches!(link.answer, Answer::None), "{:?}", link.answer);
}

// Go 1.26 `new(expr)` and Go 1.27 generic methods parse without an error, so
// the navigation fixtures that use them check the ordinary path, not recovery.
#[test]
fn go_new_expression_and_generic_methods_parse_cleanly() {
    for (path, source) in [
        (
            "new-expression.go",
            include_str!("../../server/tests/navigation/go/new-expression.go"),
        ),
        (
            "generic-methods.go",
            include_str!("../../server/tests/navigation/go/generic-methods.go"),
        ),
    ] {
        let tree = Grammar::Go
            .parse(source, Instant::now() + Duration::from_secs(5))
            .unwrap();
        assert!(!tree.root_node().has_error(), "{path} has a parse error");
    }
}

#[test]
fn rust_glob_answers_are_lists_in_an_incomplete_index() {
    let user = "use crate::model::*;\nfn sell() { price(); }";
    for incomplete in [false, true] {
        let mut index = Index::default();
        index.incomplete = incomplete;
        add(&mut index, "src/lib.rs", "mod model;\nmod user;", false);
        add(&mut index, "src/model.rs", "pub fn price() {}", false);
        add(&mut index, "src/user.rs", user, false);
        let badge = match lookup(&index, "src/user.rs", user, "price") {
            Answer::Jump { badge, .. } | Answer::Matches { badge, .. } => badge,
            other => panic!("{other:?}"),
        };
        assert_eq!(badge == Badge::BestMatches, incomplete);
    }
}

/// The links of a response keep what a file's imports supply for a name. Two
/// files with one parse, in two crates, and two functions with globs of their
/// own must not take each other's.
#[test]
fn rust_kept_lookups_stay_with_their_file_and_imports() {
    let user = "use crate::shelf::*;\nuse crate::bin::Lid;\nfn a(_: Lid) { use crate::bin::*; price(); }\nfn b() { use crate::tub::*; price(); }\nfn c() { label(); }";
    let symbols = std::sync::Arc::new(
        Grammar::Rust
            .symbols(user, Instant::now() + Duration::from_secs(5))
            .unwrap(),
    );
    let mut index = Index::default();
    let krates = ["one", "two"];
    for krate in krates {
        let root = "mod shelf;\nmod bin;\nmod tub;\nmod user;";
        add(&mut index, &format!("{krate}/src/lib.rs"), root, false);
        for (module, text) in [
            ("shelf", "pub fn label() {}"),
            ("bin", "pub struct Lid;\npub fn price() {}"),
            ("tub", "pub fn price() {}"),
        ] {
            add(&mut index, &format!("{krate}/src/{module}.rs"), text, false);
        }
        index.insert(format!("{krate}/src/user.rs"), symbols.clone(), false);
    }
    let mut names = Vec::new();
    for krate in krates {
        let path = format!("{krate}/src/user.rs");
        names.extend(index.identifiers(&path, 0).map(|id| (krate, id)));
    }
    for _ in 0..2 {
        let mut page = Candidates::default();
        for (krate, id) in &names {
            let span = id.span();
            let module = match (span.line, span.columns[0]) {
                (3, 9) | (3, 35) => "bin",
                (4, 29) => "tub",
                (5, 10) => "shelf",
                _ => continue,
            };
            let link = id.preload(&mut page);
            let Answer::Jump { target, .. } = link.answer else {
                panic!("{link:?}")
            };
            assert_eq!(target.path, format!("{krate}/src/{module}.rs"), "{span:?}");
        }
        names.reverse();
    }
}

/// A `use` over 8 KiB is not read, so a module that globs this one cannot
/// rule out another `price`.
#[test]
fn rust_a_module_with_unread_imports_may_supply_any_name() {
    let names = (0..1024)
        .map(|i| format!("price as p{i}"))
        .collect::<Vec<_>>();
    let big = format!("pub use crate::other::{{price, {}}};\n", names.join(", "));
    let user = "use crate::big::*;\nuse crate::model::*;\nfn sell() { price(); }";
    let mut index = Index::default();
    add(
        &mut index,
        "src/lib.rs",
        "mod big;\nmod model;\nmod other;\nmod user;",
        false,
    );
    add(&mut index, "src/big.rs", &big, false);
    add(&mut index, "src/model.rs", "pub fn price() {}", false);
    add(&mut index, "src/other.rs", "pub fn price() {}", false);
    add(&mut index, "src/user.rs", user, false);
    assert!(matches!(
        lookup(&index, "src/user.rs", user, "price"),
        Answer::Matches { .. }
    ));
}

#[test]
fn skipped_headers_still_compete_for_an_include() {
    for skipped in ["decl.hpp", "alt/decl.hpp"] {
        let mut index = Index::default();
        add(
            &mut index,
            "dir/decl.hpp",
            "namespace lib { int compute(); }",
            false,
        );
        let source = "#include \"decl.hpp\"\nint x=lib::compute();";
        add(&mut index, "use.cpp", source, false);
        assert!(matches!(
            lookup(&index, "use.cpp", source, "compute"),
            Answer::Jump { .. }
        ));
        index.add_unread(UnreadFile::skipped(
            skipped,
            Grammar::Cpp,
            Some(b"// unrelated"),
            || false,
        ));
        for _ in 0..2 {
            assert!(matches!(
                lookup(&index, "use.cpp", source, "compute"),
                Answer::Matches { .. }
            ));
            assert!(index.unsure_at("use.cpp", 2, 12));
        }
    }
}

#[test]
fn a_skipped_package_prefix_only_blocks_matching_java_imports() {
    let mut index = Index::default();
    let source = "package app; import ext.lib.Remote; class Use { Remote field; }";
    add(&mut index, "Use.java", source, false);
    index.add_unread(UnreadFile::skipped(
        "Other.java",
        Grammar::Java,
        Some(b"package foo; class Other {}"),
        || false,
    ));
    assert!(matches!(
        lookup(&index, "Use.java", source, "Remote"),
        Answer::Outside { .. }
    ));
    assert!(!index.unsure_at("Use.java", 1, 49));
    index.add_unread(UnreadFile::skipped(
        "Dummy.java",
        Grammar::Java,
        Some(b"package ext; class Dummy {}"),
        || false,
    ));
    assert!(matches!(
        lookup(&index, "Use.java", source, "Remote"),
        Answer::None
    ));
    assert!(index.unsure_at("Use.java", 1, 49));
    add(&mut index, "unrelated.ts", "const Y=1;", false);
    assert!(!index.unsure_references("unrelated.ts"));
}

#[test]
fn python_collision_survives_cached_reexports_without_duplicate_modules() {
    let mut index = Index::default();
    add(&mut index, "p/__init__.pyi", "from .impl import x", false);
    add(&mut index, "p/impl.py", "def x(): pass", false);
    add(&mut index, "bridge.py", "from p import x as y", false);
    let src = "from bridge import y\nfrom bridge import y\nresult = y";
    add(&mut index, "use.py", src, false);
    assert!(matches!(
        lookup(&index, "use.py", src, "y"),
        Answer::Jump { .. }
    ));
    add(&mut index, "p/x.py", "", false);
    for _ in 0..2 {
        let Answer::Matches { targets, .. } = lookup(&index, "use.py", src, "y") else {
            panic!("expected both the re-export and the submodule");
        };
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].path, "p/impl.py");
        assert_eq!(targets[1].path, "p/x.py");
        assert!(targets[1].kind.is_none());
    }
}

#[test]
fn python_reexported_type_alias_keeps_annotation_uses() {
    let mut index = Index::default();
    add(
        &mut index,
        "p/types.py",
        "Mode = Literal[False, 'auto']",
        false,
    );
    add(
        &mut index,
        "p/__init__.py",
        "from .types import Mode",
        false,
    );
    add(
        &mut index,
        "use.py",
        "from p import Mode\ndef run(mode: Mode): pass",
        false,
    );
    for (path, col) in [("p/types.py", 1), ("use.py", 15)] {
        let Answer::Matches { targets, .. } = index.references(path, 1, col, 0) else {
            panic!()
        };
        assert!(
            targets
                .iter()
                .any(|t| t.path == "use.py" && t.span.line == 2),
            "{targets:?}"
        );
    }
}

#[test]
fn commonjs_export_aliases_exclude_jumps_to_other_declarations() {
    let mut index = Index::default();
    let src = "function c() {}\nfunction d() {}\nmodule.exports = { b: c, other: d }";
    add(&mut index, "dep.js", src, false);
    add(
        &mut index,
        "other.js",
        "function z() {}\nmodule.exports = { b: z, unrelated: z }",
        false,
    );
    add(
        &mut index,
        "bridge.js",
        "module.exports = require('./dep')",
        false,
    );
    add(
        &mut index,
        "spread.js",
        "module.exports = {...require('./dep')}",
        false,
    );
    let app = "const m = require('./bridge')
m.b()
m.other()
const n = require('./other')
n.b()
const {b: alias, other: different} = require('./dep')
alias()
different()
const loose = require('./spread')
loose.b()
loose.other()
loose.unrelated()
unknown.b()";
    add(
        &mut index,
        "es.mjs",
        "import m from './dep.js';\nm.b()",
        false,
    );
    add(&mut index, "app.js", app, true);
    assert!(
        matches!(index.lookup("app.js", 2, 3), Answer::Jump {target, ..} if target.path == "dep.js" && target.span.line == 1)
    );
    assert_eq!(
        uses(&index, "dep.js", src, "c()"),
        [
            "app.js:10:7",
            "app.js:2:3",
            "app.js:7:1",
            "dep.js:3:23",
            "es.mjs:2:3"
        ]
    );
}

fn commonjs_target(source: &str, dependency: &str, expected: &str) {
    let mut index = Index::default();
    add(
        &mut index,
        "plain.js",
        "function a() {}\nmodule.exports = {a}",
        false,
    );
    add(&mut index, "dep.js", dependency, false);
    add(&mut index, "app.js", source, false);
    let result = lookup(&index, "app.js", source, "useMe");
    assert!(
        matches!(&result, Answer::Jump {target, ..} if target.path == expected),
        "{source} / {dependency}: {result:?}"
    );
}

#[test]
fn commonjs_only_follows_an_unmodified_loader() {
    let call = "const {a: useMe} = require('./dep'); useMe()";
    commonjs_target(
        call,
        "other.require = function(){}; module.exports = require('./plain')",
        "plain.js",
    );
    let forward = "module.exports = require('./plain')";
    commonjs_target(call, forward, "plain.js");
    for prefix in [
        "function require() {return {a: 2}}",
        "require = () => ({a: 2});",
    ] {
        commonjs_target(&format!("{prefix}\n{call}"), forward, "app.js");
        commonjs_target(call, &format!("{prefix}\n{forward}"), "app.js");
        commonjs_target(
            call,
            &format!("{prefix}\nconst {{a}} = require('./plain'); module.exports = {{a}}"),
            "app.js",
        );
    }
    for other in [
        "module.exports = load('./plain')",
        "exports = require('./plain')",
        "other.exports = require('./plain')",
        "module.exportsMore = require('./plain')",
        "const exports = {}; exports.a = () => {}",
        "const {exports} = obj; exports.a = () => {}",
        "const {module} = obj; module.exports = require('./plain')",
    ] {
        commonjs_target(call, other, "app.js");
    }
}

#[test]
fn commonjs_does_not_copy_a_function_or_ignore_an_overwrite() {
    let call = "const {a: useMe} = require('./dep'); useMe()";
    commonjs_target(call, "function a(){}; module.exports = {a}", "dep.js");
    commonjs_target(
        call,
        "function a(){}; module.exports = {a, ...require('./plain')}",
        "app.js",
    );
    let whole = "const useMe = require('./dep'); useMe()";
    for rhs in ["class {}", "() => {}", "function() {}"] {
        commonjs_target(whole, &format!("module.exports = {rhs}"), "dep.js");
    }
    let mut index = Index::default();
    add(&mut index, "fn.js", "module.exports = () => {}", false);
    add(
        &mut index,
        "dep.js",
        "module.exports = {...require('./fn')}",
        false,
    );
    add(&mut index, "app.js", whole, false);
    assert!(
        matches!(lookup(&index, "app.js", whole, "useMe"),Answer::Jump {target, ..} if target.path == "app.js")
    );
}

#[test]
fn commonjs_rejects_ambiguous_or_mutated_exports() {
    let call = "const {a: useMe} = require('./dep'); useMe()";
    for good in [
        "const moduleName = 'dep'; exports.a = () => {}",
        "module.exports.a = () => {}",
        "function a(){}; module.exports = {a}",
    ] {
        commonjs_target(call, good, "dep.js");
        for change in [
            "delete module.exports.a",
            "module.exports['a'] = 3",
            "module.exports.a = () => {}",
            "module.exports.a = null",
            "if (ok) module.exports.extra = 2",
            "Object.assign(module.exports, {a: 3})",
            "module.exports.a++",
            "module.exports.a += 1",
            "module.exports.extra += 1",
            "x = module.exports.extra",
            "for (module.exports.extra = 1; ok;) {}",
        ] {
            commonjs_target(call, &format!("{good}; {change}"), "app.js");
        }
    }
    for bad in [
        "function a(){}; module.exports = {a, [other]: null}",
        "function a(){}; module.exports = {a, a: null}",
        "function a(){}; module.exports = {a}; module.exports = null",
        "function a(){}; module.exports = {}; module.exports = {a}",
        "function a(){}; module.exports = {a}; exports.extra = 3",
        "function a(){}; exports.extra = 3; module.exports = {a}",
        "function a(){}; module.exports = {a}; Object.defineProperty(module.exports, 'a', {value: 3})",
        "function a(){}; module.exports = {a}; mutate(module.exports, '__esModule')",
        "function a(){}; module.exports = {a}; Object.defineProperty(other, '__esModule', module.exports)",
        "function a(){}; module.exports = {a}; changed = module.exports",
        "function a(){}; module.exports = {a}; x = module.exports.a",
        "function a(){}; if (test) module.exports = {a}",
        "function a(){}; module.exports = {a}; if (test) module.exports = {}",
        "function a(){}; module.exports = {a}; if (test) { module.exports.b = 1 }",
        "if (ok) exports.a = () => {}",
        "function a(){}; module.exports = {a}; module['exports'] = {}",
        "function a(){}; module.exports = {a}; Object.assign(module.exports, {a: 3, flag: \"__esModule\"})",
    ] {
        commonjs_target(call, bad, "app.js");
    }
}

#[test]
fn commonjs_multiple_declarations_keep_the_local_answer() {
    let mut index = Index::default();
    add(
        &mut index,
        "dep.js",
        "function a(){}; function a(){}; module.exports = {a}",
        false,
    );
    let app = "const {a} = require('./dep'); a()";
    add(&mut index, "app.js", app, false);
    assert!(
        matches!(lookup(&index, "app.js", app, "a"),Answer::Jump {target, ..} if target.path=="app.js")
    );
    let duplicate = "var run = require('./fn'); var run = local; run()";
    add(&mut index, "fn.js", "module.exports = () => {}", false);
    add(&mut index, "dub.js", duplicate, false);
    assert!(matches!(
        lookup(&index, "dub.js", duplicate, "run"),
        Answer::Matches {targets, ..} if targets.len() == 2
    ));
}

#[test]
fn commonjs_incomplete_index_marks_anonymous_targets() {
    let mut index = Index::default();
    let app = "const make = require('./x'); make()";
    add(&mut index, "x/index.js", "module.exports = () => 1", false);
    add(&mut index, "app.js", app, false);
    assert!(
        matches!(lookup(&index, "app.js", app, "make"),Answer::Jump {target, ..} if target.path == "x/index.js")
    );
    index.incomplete = true;
    assert!(matches!(
        lookup(&index, "app.js", app, "make"),
        Answer::Matches {
            badge: Badge::BestMatches,
            ..
        }
    ));
}

#[test]
fn commonjs_exact_path_wins_and_trailing_slash_requires_a_directory() {
    let mut index = Index::default();
    for path in ["x.js", "x.js.js", "x/index.js"] {
        add(
            &mut index,
            path,
            "function a(){}; module.exports = {a}",
            false,
        );
    }
    add(
        &mut index,
        "via.js",
        "const {a} = require('./x'); module.exports = {a}",
        false,
    );
    let app = "const {a: exact} = require('./x.js'); exact()\nconst {a: folder} = require('./x/'); folder()\nconst {a: forwarded} = require('./via'); forwarded()";
    add(&mut index, "app.js", app, false);
    for (name, expected) in [
        ("exact", "x.js"),
        ("folder", "x/index.js"),
        ("forwarded", "x.js"),
    ] {
        assert!(
            matches!(lookup(&index, "app.js", app, name),Answer::Jump {target, ..} if target.path == expected),
            "{name}"
        );
    }
    index.add_require_blocker("x");
    assert!(
        matches!(lookup(&index, "app.js", app, "forwarded"),Answer::Jump {target, ..} if target.path == "app.js")
    );
}

#[test]
fn commonjs_stops_before_an_index_when_a_non_source_file_wins() {
    for blocker in ["x/package.json", "x.json", "x.node"] {
        let mut index = Index::default();
        index.add_require_blocker(blocker);
        add(
            &mut index,
            "x/index.js",
            "function a(){}; module.exports = {a}",
            false,
        );
        add(
            &mut index,
            "via.js",
            "module.exports = require('./x')",
            false,
        );
        let app = "const {a} = require('./via'); a()";
        add(&mut index, "app.js", app, false);
        assert!(
            matches!(lookup(&index, "app.js", app, "a"),Answer::Jump {target, ..} if target.path == "app.js"),
            "{blocker}"
        );
    }
}

#[test]
fn commonjs_skipped_files_give_best_matches() {
    let mut index = Index::default();
    add(&mut index, "x/index.js", "exports.a = () => {}", false);
    let app = "const {a: y} = require('./x'); y()";
    add(&mut index, "app.js", app, false);
    index.incomplete = true;
    assert!(matches!(
        lookup(&index, "app.js", app, "y"),
        Answer::Matches {
            badge: Badge::BestMatches,
            ..
        }
    ));
}

#[test]
fn commonjs_declining_keeps_the_existing_member_jump() {
    let app = "const m = require('./x'); m.a()";
    for extra in [
        "exports[Symbol()] = 1",
        "const z = exports.a",
        "exports.module = 1",
        "exports.exports = 1",
        "if (true) exports.b = 1",
        "function f(exports) { return exports.a }",
        "delete exports.a",
    ] {
        let mut index = Index::default();
        add(
            &mut index,
            "x.js",
            &format!("exports.a = function old() {{}}\n{extra}"),
            false,
        );
        add(&mut index, "app.js", app, false);
        assert!(
            matches!(lookup(&index,"app.js",app,"a()"),Answer::Jump{target,badge:Badge::Resolved} if target.path=="x.js" && target.span.line==1 && target.span.columns[0]==9),
            "{extra}"
        );
    }
    commonjs_target(
        "const m = require('./dep'); m.useMe()",
        "exports = module.exports = {}; exports.useMe = function old() {}",
        "dep.js",
    );
}

#[test]
fn commonjs_member_writes_compete_across_the_snapshot() {
    let src = "function old(){}; module.exports = {a: old}";
    let app = "const m = require('./leaf'); m.a()";
    for writer in [
        "require('./leaf').a = function fresh() {}",
        "const other = require('./leaf'); const alias = other; alias.a = function fresh() {}",
        "module.exports = require('./leaf'); module.exports.a = function fresh() {}",
        r"require('./leaf').\u0061 = null",
        r"require('./leaf').\u{61} = null",
        "require('./leaf')['a'] = null",
        r"require('./leaf')['\u0061'] = null",
        r"require('./leaf')[`\x61`] = null",
        "Object.assign(require('./leaf'), {a: 2})",
        "delete require('./leaf').a",
        "require('./leaf').a++",
    ] {
        let mut index = Index::default();
        add(&mut index, "leaf.js", src, false);
        add(&mut index, "app.js", app, false);
        assert!(
            matches!(lookup(&index,"app.js",app,"a()"),Answer::Jump{target,..} if target.path=="leaf.js")
        );
        add(&mut index, "patch.js", writer, false);
        let answer = lookup(&index, "app.js", app, "a()");
        assert!(
            !matches!(answer, Answer::Jump { .. }),
            "{writer}: {answer:?}"
        );
    }
    let call = "const {a: useMe} = require('./dep'); useMe()";
    for dep in [
        "exports.a = function old() {}; this.a = function fresh() {}",
        r"function old(){}; module.exports = {a: old}; module.exports.\u0061 = null",
        "function old(){}; module.exports = {a: old}; const alias = {module}; alias.module.exports = {}",
        "function old(){}; module.exports = {a: old}; module.exports.b = 2; module.exports.b = 3",
        "module.exports = require('./plain'); module.exports.extra = 3",
    ] {
        commonjs_target(call, dep, "app.js");
    }
}

#[test]
fn commonjs_uses_only_the_outer_require_and_relative_paths() {
    for prefix in [
        r"requ\u0069re = () => ({a: 2});",
        "arguments[1] = () => ({a: 2});",
        "(() => {arguments[1] = null})()",
    ] {
        commonjs_target(
            &format!("{prefix} const {{a: useMe}} = require('./dep'); useMe()"),
            "module.exports = require('./plain')",
            "app.js",
        );
    }
    let app = "const {a: useMe} = require('./dep'); useMe()";
    commonjs_target(
        app,
        "function f(require) {return arguments[0]} module.exports = require('./plain')",
        "plain.js",
    );
    let mut index = Index::default();
    add(&mut index, "empty.js", "module.exports = {}", false);
    add(
        &mut index,
        "leaf.js",
        "function old(){}; module.exports = {a:old}",
        false,
    );
    add(
        &mut index,
        "dep.js",
        "const {a} = require('./empty'); function f() {const {a} = require('./leaf')} module.exports = {a}",
        false,
    );
    add(&mut index, "app.js", app, false);
    assert!(
        matches!(lookup(&index,"app.js",app,"useMe"),Answer::Jump{target,..} if target.path=="app.js")
    );
    add(
        &mut index,
        ".x.js",
        "function old(){}; module.exports = {a:old}",
        false,
    );
    add(
        &mut index,
        "node_modules/.x/index.js",
        "exports.a = 2",
        false,
    );
    let pkg = "const m = require('.x'); m.a()";
    add(&mut index, "pkg.js", pkg, false);
    assert!(!matches!(
        lookup(&index, "pkg.js", pkg, "a()"),
        Answer::Jump { .. }
    ));
}

#[test]
fn commonjs_shares_forwarders_and_handles_root_paths() {
    let mut index = Index::default();
    add(
        &mut index,
        "index.js",
        "function old(){}; module.exports = {a: old}",
        false,
    );
    add(
        &mut index,
        "first.js",
        "module.exports = require('.')",
        false,
    );
    add(
        &mut index,
        "second.js",
        "module.exports = require('./first')",
        false,
    );
    add(
        &mut index,
        "third.js",
        "module.exports = require('./second')",
        false,
    );
    for (path, module, expected) in [
        ("sub/app.js", "..", "index.js"),
        ("one.js", "./second", "index.js"),
        ("two.js", "./third", "index.js"),
        ("sub/m.js", "../index", "index.js"),
    ] {
        let app = format!("const {{a}} = require('{module}'); a()");
        add(&mut index, path, &app, false);
        assert!(
            matches!(lookup(&index,path,&app,"a()"),Answer::Jump{target,..} if target.path==expected),
            "{module}"
        );
    }
}

#[test]
fn commonjs_binding_identity_and_alias_sites() {
    let mut index = Index::default();
    let dep = "function c() {}\nconst other = {b(){}};\nmodule.exports = { b: c, d(){} }";
    add(&mut index, "x.js", dep, false);
    add(
        &mut index,
        "y.js",
        "function other(){}; module.exports = {b:other}",
        false,
    );
    let app = "import {b as renamed} from './x.js'\nrenamed()\nconst m = require('./x')\nm.b()\nm.d()\nconst z = require('./y')\nz.b()\nunknown.b()\nconst unrelated = {renamed}\nunrelated.renamed()\nm.renamed()";
    add(&mut index, "use.mjs", app, true);
    let sites = uses(&index, "x.js", dep, "c()");
    assert!(sites.contains(&"use.mjs:2:1".to_string()), "{sites:?}");
    assert!(sites.contains(&"use.mjs:4:3".to_string()), "{sites:?}");
    assert!(
        !sites.iter().any(|s| s.starts_with("use.mjs:7:")
            || s.starts_with("use.mjs:8:")
            || s.starts_with("use.mjs:11:")
            || s.starts_with("use.mjs:10:")),
        "{sites:?}"
    );
    let provider = "const x = {read(){}}\nmodule.exports = {read(){}}";
    add(&mut index, "methods.js", provider, false);
    let call = "const {read} = require('./methods'); read()";
    add(&mut index, "use.js", call, false);
    assert!(
        matches!(lookup(&index,"use.js",call,"read()"),Answer::Jump{target,..} if target.path=="methods.js" && target.span.line==2)
    );
}

#[test]
fn commonjs_forwarding_only_follows_the_matching_declaration() {
    let app = "const {a: useMe} = require('./dep'); useMe()";
    for dep in [
        "const other = require('./plain'); function a(){}; module.exports = {a}",
        "function f(){ const {a} = require('./plain') }; function a(){}; module.exports = {a}",
        "const o = {module: 1}; function a(){}; module.exports = {a}",
        "other.c = function(){}; function c(){}; module.exports = {a:c}",
        "const o = {require(){}}; function a(){}; module.exports = {a}",
        "function a(){}; module.exports = {a}; exportsOther = 1",
        "function a(){}; module.exports = {a}; exportsIgnored = 1; module.exports.require = 2",
    ] {
        commonjs_target(app, dep, "dep.js");
    }
    for dep in [
        "const {a} = require('./dep'); module.exports = {a}",
        "module.exports = require('./dep')",
        "module.exports = require('plain')",
        "export function other(){}; function a(){}; module.exports = {a}",
        "const module = {}; function a(){}; module.exports = {a}",
        "function a(){}; module.exports = {a}; const obj = {exports}",
        "function a(){}; module.exports = {a}; module.exports = require('./plain')",
    ] {
        commonjs_target(app, dep, "app.js");
    }
    commonjs_target(
        "function f(){ const {a: useMe} = require('./dep'); useMe() }",
        "module.exports = require('./plain')",
        "app.js",
    );
    commonjs_target(
        "const {a: useMe} = require('./dep'); useMe()",
        "function a(){}; module.exports = {a}; module.exports.module = 1",
        "dep.js",
    );
}

#[test]
fn commonjs_cache_tracks_the_snapshot_and_respects_packages() {
    let mut index = Index::default();
    add(
        &mut index,
        "via.js",
        "module.exports = require('./leaf')",
        false,
    );
    let app = "const {a} = require('./via'); a()";
    add(&mut index, "app.js", app, false);
    let check = |index: &Index, path: &str| {
        assert!(
            matches!(lookup(index,"app.js",app,"a()"), Answer::Jump {target,..} if target.path==path),
            "{path}"
        )
    };
    check(&index, "app.js");
    add(
        &mut index,
        "leaf.js",
        "function a(){}; module.exports = {a}",
        false,
    );
    check(&index, "leaf.js");
    index.add_require_blocker("leaf");
    check(&index, "app.js");
    let pkg = "import {a} from 'leaf'; a()";
    add(&mut index, "package.mjs", pkg, false);
    assert!(
        !matches!(lookup(&index,"package.mjs",pkg,"a()"),Answer::Jump{target,..} if target.path=="leaf.js")
    );
}

#[test]
fn commonjs_whole_binding_is_an_alias_only_after_its_initializer() {
    let mut index = Index::default();
    let src = "function make(){}; module.exports=make";
    add(&mut index, "factory.js", src, false);
    let app = "run()\nvar run = require('./factory')\nrun()";
    add(&mut index, "app.js", app, true);
    assert!(
        !matches!(index.lookup("app.js",1,1), Answer::Jump{target,..} if target.path=="factory.js")
    );
    assert!(uses(&index, "factory.js", src, "make()").contains(&"app.js:3:1".to_string()));
}

#[test]
fn commonjs_renamed_binding_lists_each_member_once() {
    let mut index = Index::default();
    add(
        &mut index,
        "x.js",
        "function a(){}; module.exports = {a}",
        false,
    );
    let app = "const {a: renamed} = require('./x')\nconst m = require('./x')\nm.a()\nrenamed()";
    add(&mut index, "app.js", app, true);
    let sites = uses(&index, "app.js", app, "renamed()");
    assert_eq!(
        sites.iter().filter(|s| s.as_str() == "app.js:3:3").count(),
        1,
        "{sites:?}"
    );
}

#[test]
fn commonjs_compares_writes_with_the_final_export() {
    let mut index = Index::default();
    add(&mut index, "leaf.js", "exports.a = function old(){}", false);
    add(
        &mut index,
        "via.js",
        "const {a} = require('./leaf'); module.exports = {a}",
        false,
    );
    let app = "const {a} = require('./via'); a()";
    add(&mut index, "app.js", app, false);
    assert!(
        matches!(lookup(&index,"app.js",app,"a()"),Answer::Jump{target,..} if target.path=="leaf.js")
    );
    add(
        &mut index,
        "patch.js",
        "require('./via').a = function fresh() {}",
        false,
    );
    assert!(
        matches!(lookup(&index,"app.js",app,"a()"),Answer::Jump{target,..} if target.path=="app.js")
    );
}

#[test]
fn commonjs_mutation_identity_needs_file_and_byte() {
    let app = "const {a: useMe} = require('./dep'); useMe()";
    let dep = "function old(){}; module.exports = {a:old}";
    commonjs_target(&format!("consumer.a = 2;\n{app}"), dep, "app.js");
    commonjs_target(app, &format!("{dep}; require('./dep').a = 2"), "app.js");
}

#[test]
fn references_include_enum_member_types() {
    let mut index = Index::default();
    add(
        &mut index,
        "dir.ts",
        "enum Dir { Up }\nlet t: Dir.Up = Dir.Up;",
        false,
    );
    for (line, column) in [(1, 12), (2, 12), (2, 21)] {
        let Answer::Matches { targets, .. } = index.references("dir.ts", line, column, 0) else {
            panic!("expected enum references");
        };
        assert_eq!(
            targets
                .iter()
                .map(|t| (t.span.line, t.span.columns[0]))
                .collect::<Vec<_>>(),
            [(2, 12), (2, 21)]
        );
    }
}

#[test]
fn enum_type_references_exclude_calls_variables_and_other_languages() {
    for (path, source, name) in [
        ("dir.ts", "enum Dir { Up }\nother.Up();", "Up"),
        ("dir.ts", "const Up = 1;\nlet t: Dir.Up;", "Up"),
        ("dir.c", "enum Dir { Up };\nstruct Up *p;", "Up"),
    ] {
        let mut index = Index::default();
        add(&mut index, path, source, false);
        assert!(
            uses(&index, path, source, name).is_empty(),
            "{path} {source}"
        );
    }
}

#[test]
fn preloaded_enum_candidates_respect_shadowing_scope() {
    let mut index = Index::default();
    let source = "enum Color { Red }\nfunction a(Color: { Red: number }) { return Color.Red; }\nfunction b(Color: { Red: number }) { return Color.Red; }";
    add(&mut index, "colors.ts", source, false);
    let mut page = Candidates::default();
    let mut reads = index
        .identifiers("colors.ts", 0)
        .filter(|n| matches!((n.span().line, n.span().columns[0]), (2, 51) | (3, 51)))
        .map(|n| n.preload(&mut page).answer);
    let (Some(Answer::Candidates { id: a }), Some(Answer::Candidates { id: b })) =
        (reads.next(), reads.next())
    else {
        panic!("expected candidates for both reads");
    };
    assert_ne!(a, b);
}

#[test]
fn preloaded_renamed_import_does_not_reuse_bare_candidates() {
    let mut index = Index::default();
    add(
        &mut index,
        "other.ts",
        "export abstract class Model {}",
        false,
    );
    add(
        &mut index,
        "use.ts",
        "Model;\nimport { Model as Alias } from 'pkg';",
        false,
    );
    let mut page = Candidates::default();
    let mut names = index
        .identifiers("use.ts", 0)
        .map(|n| n.preload(&mut page).answer);
    assert!(matches!(names.next(), Some(Answer::Candidates { .. })));
    assert!(matches!(names.next(), Some(Answer::None)));
}

#[test]
fn commonjs_export_of_a_class_merged_with_a_namespace_jumps_to_the_class() {
    let mut index = Index::default();
    let dep = "class Bar {}\nnamespace Bar { export const y = 1; }\nmodule.exports = { Bar };";
    add(&mut index, "dep.ts", dep, false);
    let app = "import { Bar } from './dep';\nnew Bar();";
    add(&mut index, "app.ts", app, false);
    assert!(
        matches!(lookup(&index, "app.ts", app, "Bar()"), Answer::Jump { target, .. } if target.path == "dep.ts" && target.span.line == 1)
    );
}

#[test]
fn references_cross_files_for_members_of_a_declaration_file_namespace() {
    let mut index = Index::default();
    let types = "export namespace Lin { interface G { x: string } }";
    add(&mut index, "t.d.ts", types, false);
    let app = "import { Lin } from './t';\nlet g: Lin.G;";
    add(&mut index, "app.ts", app, false);
    assert_eq!(uses(&index, "t.d.ts", types, "G {"), ["app.ts:2:12"]);
}

#[test]
fn references_cross_files_for_members_of_a_dotted_namespace() {
    let mut index = Index::default();
    let lib = "export namespace A.B { export const deep = 1; }";
    add(&mut index, "lib.ts", lib, false);
    let app = "import { A } from './lib';\nA.B.deep;";
    add(&mut index, "app.ts", app, false);
    assert_eq!(uses(&index, "lib.ts", lib, "deep"), ["app.ts:2:5"]);
}

#[test]
fn an_unread_kotlin_file_marks_only_java_imports() {
    let mut index = Index::default();
    let source = "package app; import ext.lib.Remote; class Use { Remote field; Use next; }";
    add(&mut index, "Use.java", source, false);
    index.add_jvm_packages(None);
    assert!(matches!(
        lookup(&index, "Use.java", source, "Remote"),
        Answer::None
    ));
    assert!(index.unsure_at("Use.java", 1, 49));
    let next = source.find("Use next").unwrap() as u32 + 1;
    assert!(matches!(
        index.lookup("Use.java", 1, next),
        Answer::Jump { .. }
    ));
    assert!(!index.unsure_at("Use.java", 1, next));
}

#[test]
fn custom_properties_have_a_card_and_uses_across_stylesheets() {
    let mut index = Index::default();
    let tokens = ":root {\n  /* The brand\n   * colour. */\n  --brand: #06c;\n  --🍐é: 1; }\n";
    let page = "a { color: var(--brand); order: var(--brand-dark); }\n";
    add(&mut index, "tokens.css", tokens, false);
    add(&mut index, "page.css", page, false);
    add(&mut index, "print.less", "b { color: var(--brand) }", true);
    let Answer::Jump { target, badge } = lookup(&index, "page.css", page, "--brand)") else {
        panic!()
    };
    assert_eq!((badge, target.path), (Badge::Resolved, "tokens.css"));
    assert_eq!(target.signature, Some("--brand: #06c;"));
    assert_eq!(target.documentation, Some("The brand colour."));
    let Answer::Matches { targets, .. } = index.references("tokens.css", 4, 3, 0) else {
        panic!()
    };
    let uses = targets.iter().map(|t| (t.path, t.span.columns));
    assert_eq!(
        uses.collect::<Vec<_>>(),
        [("print.less", [16, 22]), ("page.css", [16, 22])]
    );
    // Only a file with a custom property has a line that is too long.
    let long = format!("a {{ background: url({}) }}", "x".repeat(16 << 10));
    let deadline = Instant::now() + Duration::from_secs(5);
    let read = |s: &str| Grammar::Css.symbols(s, deadline).is_ok();
    assert!(read(&long));
    assert!(!read(&format!("{long} b {{ --c: 1 }}")));
}

#[test]
fn stylesheets_leave_the_answers_of_modules_alone() {
    let modules = [
        ("lib.ts", "export function f() {}\n"),
        (
            "main.ts",
            "export * from './Page.vue';\nexport * from './lib';\n",
        ),
        (
            "other.ts",
            "export * from './App.vue';\nexport const g = 1;\n",
        ),
        (
            "caller.ts",
            "import { f } from './main';\nimport { g } from './other';\nf(g);\n",
        ),
        ("main.py", "import statistics\nstatistics.mean([1])\n"),
    ];
    let answers = |styles: bool| {
        let mut index = Index::default();
        for (path, source) in modules {
            add(&mut index, path, source, false);
        }
        // A component's own exports stay unknown, whether it was read or not.
        if styles {
            add(&mut index, "Page.vue", "<style>p { --a: 1; }", false);
            add(&mut index, "statistics/page.css", "p { --a: 1; }", false);
            let skipped = UnreadFile::skipped("App.vue", Grammar::Css, None, || false);
            index.add_unread(skipped);
        }
        ["caller.ts", "main.py"].map(|path| {
            let links = index.links(path).collect::<Vec<_>>();
            format!("{links:?}")
        })
    };
    assert_eq!(answers(true), answers(false));
}

#[test]
fn stylesheets_of_any_content_take_time_in_proportion_to_their_length() {
    const SIZE: usize = 256 << 10;
    let later = Instant::now() + Duration::from_secs(86_400);
    let fill = |part: &str| part.repeat(SIZE / part.len());
    // Compare with an ordinary stylesheet of the same length on the same
    // machine, which takes longer than most of these. Reading a run of dashes
    // again from each of them takes thousands of times as long.
    let ordinary = fill(".a {\n  --b: 1px;\n  color: var(--b);\n}\n");
    let time = || {
        let start = Instant::now();
        assert!(Grammar::Css.symbols(&ordinary, later).is_ok());
        start.elapsed()
    };
    let allowed = 10 * (0..5).map(|_| time()).max().unwrap();
    // A reader that takes too long is left behind on its thread.
    let in_time = |source: &str| {
        let source = source.to_owned();
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = Grammar::Css.symbols(&source, later);
            let _ = done.send(());
        });
        wait.recv_timeout(allowed).is_ok()
    };
    let spaces = " ".repeat(16_000);
    let parts = [
        "-",
        ",--a",
        "--a ",
        "var(",
        "var(--",
        "/*",
        "/**/",
        "//",
        " ",
        "@property",
        "style=\"",
        "#{",
        "#{\"\\",
        "#{$p}--a:",
        "--a:1;",
        &format!("{spaces}/**/\n--a:1;"),
        &format!("var({spaces}"),
    ];
    for part in parts {
        let line = part.repeat((16_000 / part.len()).max(1));
        // In one line, and in lines short enough to be read after a name.
        for source in [fill(part), format!("a{{--a:1;\n{}", fill(&(line + "\n")))] {
            // A busy machine can delay one reading, not each of three.
            assert!(
                (0..3).any(|_| in_time(&source)),
                "{:?} again and again",
                part.trim()
            );
        }
    }
    let late = Grammar::Css.symbols(&ordinary, Instant::now());
    assert!(matches!(late, Err(rvw_intelligence::Limit::Timeout)));
}

#[test]
fn only_a_comment_alone_above_a_custom_property_is_on_its_card() {
    for (above, documentation) in [
        ("/* Text. */\n", Some("Text.")),
        ("/* Text. */ ", None),
        ("/* Text. */\n\n", None),
        ("/* Text. */\ncolor: red; ", None),
        ("color: red; /* Text. */\n", None),
        ("/* stylelint-disable-next-line */\n", None),
    ] {
        let mut index = Index::default();
        let source = format!("a {{\n{above}--b: 1;\n}}\n");
        add(&mut index, "a.css", &source, false);
        let Answer::Jump { target, .. } = lookup(&index, "a.css", &source, "--b") else {
            panic!("{source}")
        };
        assert_eq!(target.documentation, documentation, "{source}");
    }
}

#[test]
fn custom_properties_have_the_limits_of_other_names() {
    let read = |source: &str| {
        let later = Instant::now() + Duration::from_secs(60);
        Grammar::Css.symbols(source, later).map(|s| s.len())
    };
    let name = "x".repeat(510);
    assert_eq!(read(&format!("a {{ --{name}: 1 }}")).ok(), Some(1));
    assert_eq!(read(&format!("a {{ --{name}x: 1 }}")).ok(), Some(0));
    let many = "--a:1;\n".repeat(100_001);
    let limit = read(&format!("a{{{many}")).err();
    assert_eq!(limit, Some(rvw_intelligence::Limit::Captures));
}

#[test]
fn the_names_of_skipped_stylesheets_leave_room_for_those_of_code() {
    let mut index = Index::default();
    add(&mut index, "lib.ts", "export function work() {}\n", false);
    add(
        &mut index,
        "app.ts",
        "import { work } from './lib';\nwork();\n",
        false,
    );
    // No file spells too many names, but the two stylesheets do together.
    let many = |start: usize| -> String {
        let names = start..start + 100_000;
        names.map(|n| format!("--{n:x} ")).collect()
    };
    for (path, grammar, text) in [
        ("a.css", Grammar::Css, many(0)),
        ("b.css", Grammar::Css, many(100_000)),
        ("b.ts", Grammar::Typescript, "other".into()),
    ] {
        let file = UnreadFile::skipped(path, grammar, Some(text.as_bytes()), || false);
        index.add_unread(file);
    }
    assert!(matches!(index.lookup("app.ts", 2, 1), Answer::Jump { .. }));
    // Their own names still count.
    add(
        &mut index,
        "c.css",
        "a { --10: 1; b: var(--10); --zz: 1; c: var(--zz) }",
        false,
    );
    assert!(matches!(
        index.lookup("c.css", 1, 21),
        Answer::Matches { .. }
    ));
}
