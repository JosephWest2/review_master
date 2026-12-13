use rvw_intelligence::{
    Grammar,
    navigation::{Answer, Badge, Index},
};
use std::time::{Duration, Instant};

fn build(source: &str, others: &[(&str, &str)]) -> Index {
    let mut index = Index::default();
    let clean = source.replace('§', "");
    for (path, text) in [("App.cs", clean.as_str())]
        .into_iter()
        .chain(others.iter().copied())
    {
        let symbols = Grammar::CSharp
            .symbols(text, Instant::now() + Duration::from_secs(5))
            .unwrap();
        index.insert(path.into(), symbols.into(), false);
    }
    index
}

fn check(source: &str, others: &[(&str, &str)], expected: &[&[(&str, u32)]]) {
    check_answers(source, others, expected, false);
}

fn best_matches(source: &str, others: &[(&str, &str)], expected: &[&[(&str, u32)]]) {
    check_answers(source, others, expected, true);
}

fn check_answers(source: &str, others: &[(&str, &str)], expected: &[&[(&str, u32)]], ranked: bool) {
    let index = build(source, others);
    let mut expected = expected.iter();
    for (row, line) in source.lines().enumerate() {
        for (i, (offset, _)) in line.match_indices('§').enumerate() {
            let column = (line[..offset].chars().count() - i + 1) as u32;
            let result = index.lookup("App.cs", row as u32 + 1, column);
            let want = *expected.next().unwrap();
            if ranked {
                let Answer::Matches {
                    badge: Badge::BestMatches,
                    targets,
                    ..
                } = &result
                else {
                    panic!("{line} at {column}: expected best matches, got {result:?}");
                };
                for &(path, row) in want {
                    assert!(
                        targets.iter().any(|t| t.path == path && t.span.line == row),
                        "{line} at {column}: expected {path}:{row} in {result:?}"
                    );
                }
                continue;
            }
            let targets = match &result {
                Answer::Jump { target, .. } if want.len() == 1 => std::slice::from_ref(target),
                Answer::Matches {
                    targets,
                    truncated: false,
                    badge: Badge::Scoped | Badge::Resolved,
                } if want.len() > 1 => targets.as_slice(),
                Answer::None if want.is_empty() => &[],
                _ => panic!("{line} at {column}: expected {want:?}, got {result:?}"),
            };
            assert_eq!(
                targets
                    .iter()
                    .map(|t| (t.path, t.span.line))
                    .collect::<Vec<_>>(),
                want,
                "{line} at {column}"
            );
        }
    }
    assert!(expected.next().is_none());
}

const LIB: &str = "namespace Library {
    public class Widget<T> {}
    public class Gadget {}
    public class Local {}
}";

#[test]
fn imported_types_beat_inaccessible_or_wrong_arity_siblings() {
    for ns in ["", "namespace App;"] {
        check(
            &format!(
                "using Library; {ns}
class Test {{
    void Run() {{
        _ = typeof(§Widget<int>);
        _ = typeof(§Gadget);
        _ = typeof(§Local);
        _ = typeof(§Widget);
        _ = typeof(§Gadget<int>);
    }}
}}"
            ),
            &[
                ("Lib.cs", LIB),
                (
                    "Other/Models.cs",
                    &format!(
                        "{ns}
class Widget {{}}
class Gadget<T> {{}}
file class Local {{}}"
                    ),
                ),
            ],
            &[
                &[("Lib.cs", 2)],
                &[("Lib.cs", 3)],
                &[("Lib.cs", 4)],
                &[("Other/Models.cs", 2)],
                &[("Other/Models.cs", 3)],
            ],
        );
    }
}

#[test]
fn file_types_stay_visible_in_their_file_and_hidden_elsewhere() {
    check(
        "using Library;
file class Local {}
class Test { void Run() { _ = typeof(§Local); _ = typeof(§Hidden); } }",
        &[
            ("Lib.cs", LIB),
            ("Other.cs", "class Local {} file class Hidden {}"),
        ],
        &[&[("App.cs", 2)], &[]],
    );
}

#[test]
fn imports_and_aliases_match_the_target_namespace_and_type_arguments() {
    check(
        "using Library;
using Item = Library.Widget<int>;
using Plain = Library.Widget;
class Test { void Run() {
    _ = typeof(§Item); _ = typeof(§Plain); _ = typeof(§Widget<,>);
    _ = typeof(§Widget<Gadget, Widget<int>>); _ = typeof(§Local);
} }",
        &[
            ("Lib.cs", LIB),
            (
                "More.cs",
                "namespace Library {
    class Widget {}
    class Widget<T,U> {}
    file class Local {}
}
namespace Unrelated { class Widget {} }",
            ),
            ("Other.cs", "class Item<T> {} file class Plain {}"),
        ],
        &[
            &[("Lib.cs", 2)],
            &[("More.cs", 2)],
            &[("More.cs", 3)],
            &[("More.cs", 3)],
            &[("Lib.cs", 4)],
        ],
    );
}

#[test]
fn partial_overloads_follow_their_own_namespace() {
    let panel = "partial class Panel {
    void Paint(double x) {}
    void Run() { this.§Paint(3); §Paint(3); }
}";
    let extra = "partial class Panel { void Paint(int x) {} }";
    let decoy = "namespace Other { class Panel { void Paint(long x) {} } }";
    for (app, other) in [
        (panel.to_string(), extra.to_string()),
        (
            format!("namespace App {{ {panel} }}"),
            format!("namespace App {{ {extra} }}"),
        ),
        (
            format!("namespace App.UI; {panel}"),
            format!("namespace App {{ namespace UI {{ {extra} }} }}"),
        ),
        (
            format!("namespace App {{ namespace UI {{ {panel} }} }}"),
            format!("namespace App.UI {{ {extra} }}"),
        ),
    ] {
        for (text, row) in [
            (format!("{other}\n{decoy}"), 1),
            (format!("{decoy}\n{other}"), 2),
        ] {
            let both = &[("App.cs", 2), ("Types/More.cs", row)];
            check(&app, &[("Types/More.cs", &text)], &[both, both]);
        }
    }
}

#[test]
fn same_file_parts_and_unrelated_owners() {
    check(
        "namespace N {
    partial class Panel { void Paint(double x) {} void Run() { this.§Paint(3); §Paint(3); } }
}
namespace N { partial class Panel { void Paint(int x) {} } }
namespace Elsewhere { class Panel { void Paint(int x) {} } }",
        &[(
            "Other.cs",
            "namespace N; class Panel<T> { void Paint(long x) {} }",
        )],
        &[
            &[("App.cs", 2), ("App.cs", 4)],
            &[("App.cs", 2), ("App.cs", 4)],
        ],
    );
    check(
        "namespace N {
    partial class Panel { void Run() { this.§Paint(3); §Paint(3); } }
}
namespace Other { class Panel { void Paint(long x) {} } }",
        &[(
            "Other.cs",
            "namespace N; partial class Panel { void Paint(int x) {} }",
        )],
        &[&[("Other.cs", 1)], &[("Other.cs", 1)]],
    );
}

#[test]
fn type_parameters_and_file_types_shadow_only_matching_types() {
    check(
        "using Library;
using Widget = Library.Gadget;
class Test<T> {
    void Run() { _ = typeof(§T); _ = typeof(§Widget<int>); _ = typeof(§Local); }
}
namespace Library { file class Local {} }",
        &[("Lib.cs", LIB)],
        &[&[("App.cs", 3)], &[("Lib.cs", 2)], &[("App.cs", 6)]],
    );
}

const MODELS: &str = "namespace Library { public class Model {} }
namespace Domain { public class Model {} }
namespace Domain.View { public class Item {} }
namespace Data { public class Item {} }
namespace Domain.Store { public class Model {} }
namespace Store { public class Model {} }";

#[test]
fn enclosing_namespaces_precede_compilation_unit_imports() {
    for source in [
        "using Library; namespace Domain.View { class App { §Model value; } }",
        "using Library; namespace Domain.View; class App { §Model value; }",
        "using Model = Library.Model; namespace Domain { namespace View { class App { §Model value; } } }",
    ] {
        check(source, &[("Models.cs", MODELS)], &[&[("Models.cs", 2)]]);
    }
}

#[test]
fn qualified_types_keep_their_namespace_or_alias() {
    check(
        "using D = Data;
namespace Domain.View {
    class App {
        void Run() {
            _ = typeof(Data.§Item);
            _ = typeof(global::Data.§Item);
            _ = typeof(D.§Item);
            _ = typeof(D::§Item);
            _ = typeof(Store.§Model);
            _ = typeof(global::Store.§Model);
        }
    }
}",
        &[("Models.cs", MODELS)],
        &[
            &[("Models.cs", 4)],
            &[("Models.cs", 4)],
            &[("Models.cs", 4)],
            &[("Models.cs", 4)],
            &[("Models.cs", 5)],
            &[("Models.cs", 6)],
        ],
    );
}

#[test]
fn nested_types_follow_enclosing_owners_in_order() {
    check(
        "namespace Domain.View {
    partial class Container<T> {
        public class Item {}
        public class Child { void Run() { _ = typeof(§Item); } }
        public class Middle {
            public class Item {}
            public class Child { §Item value; }
        }
    }
    class Unrelated { §Item value; Container<int>.§Item nested; }
}",
        &[
            ("Models.cs", MODELS),
            (
                "Other.cs",
                "namespace Domain.View; class Container { public class Item {} }",
            ),
        ],
        &[
            &[("App.cs", 3)],
            &[("App.cs", 6)],
            &[("Models.cs", 3)],
            &[("App.cs", 3)],
        ],
    );
}

#[test]
fn directives_belong_to_their_own_namespace_body() {
    check(
        "using Library;
namespace Domain.View { using Store; class A { §Model a; } }
namespace Domain.View { using Model = global::Store.Model; class B { §Model b; } }
namespace Domain.View { class C { §Model c; } }
namespace Sibling { class D { §Model d; } }",
        &[("Models.cs", MODELS)],
        &[
            &[("Models.cs", 5)],
            &[("Models.cs", 6)],
            &[("Models.cs", 2)],
            &[("Models.cs", 1)],
        ],
    );
    check(
        "using Library; namespace Domain.View; using Store; class A { §Model a; }",
        &[("Models.cs", MODELS)],
        &[&[("Models.cs", 5)]],
    );
}

#[test]
fn aliases_bind_before_ordinary_imports_at_the_same_level() {
    check(
        "using Library;
using Model = Store.Model;
namespace App { class A { §Model a; §Item b; } }
namespace Other { using Model = Domain.Model; class B { §Model a; } }",
        &[("Models.cs", MODELS), ("Globals.cs", "global using Data;")],
        &[
            &[("Models.cs", 6)],
            &[("Models.cs", 4)],
            &[("Models.cs", 2)],
        ],
    );
}

#[test]
fn a_directive_can_use_outer_aliases_and_import_nested_types() {
    check(
        "using Outer = Library.Box<int>;
namespace Domain.View {
    using static Outer;
    class App { §Model a; Outer.§Model b; }
}",
        &[
            ("Models.cs", MODELS),
            (
                "Box.cs",
                "namespace Library;
class Box { public class Model {} }
class Box<T> { public class Model {} }",
            ),
        ],
        &[&[("Box.cs", 3)], &[("Box.cs", 3)]],
    );
}

#[test]
fn uncertain_qualifiers_do_not_fall_through_to_a_bare_type() {
    let source = "using Data;
namespace App.View {
    class Test { Missing.Item a; Local.Item b; }
}
namespace App.Local.More { class Example {} }
namespace Local { class Item {} }";
    let index = build(source, &[("Models.cs", MODELS)]);
    for (offset, _) in source.lines().nth(2).unwrap().match_indices("Item") {
        let answer = index.lookup("App.cs", 3, offset as u32 + 1);
        assert!(
            matches!(answer, Answer::Matches {
            badge: Badge::BestMatches, ref targets, ..
        } if targets.len() == 3),
            "{answer:?}"
        );
    }
}

#[test]
fn static_imports_need_evidence_of_accessible_static_members() {
    let lib = "namespace Root;
public class Item {}
public static class Defaults {
    public static string Label() => \"outer\";
    public static int Price() => 1;
    public static int Value => 2;
    public static int Count;
}
public class Local {
    private class Item {}
    public string Label() => \"instance\";
    private static int Price() => 3;
    public int Value => 4;
    static int Count;
    public static int Total() => 5;
    public const int Limit = 6;
    public static int Sum, Average;
}
public enum Color { Blue }";
    let imports = "using static Root.Defaults;
namespace Root.View;
using static Local;";
    best_matches(
        &format!(
            "{imports}
class App {{
    System.Type Model => typeof(§Item);
    string Name() => §Label();
    int Cost() => §Price() + §Value + §Count;
}}"
        ),
        &[("Lib.cs", lib)],
        &[
            &[("Lib.cs", 2)],
            &[("Lib.cs", 4)],
            &[("Lib.cs", 5)],
            &[("Lib.cs", 6)],
            &[("Lib.cs", 7)],
        ],
    );
    check(
        &format!(
            "{imports}
using static Color;
class App {{ int Cost() => §Total() + §Limit + §Average + (int)§Blue; }}"
        ),
        &[("Lib.cs", lib)],
        &[
            &[("Lib.cs", 15)],
            &[("Lib.cs", 16)],
            &[("Lib.cs", 17)],
            &[("Lib.cs", 19)],
        ],
    );
}

#[test]
fn a_base_member_can_hide_an_enclosing_declaration() {
    best_matches(
        "class Base { public class Widget {} }
class Outer {
    public class Widget {}
    public class Derived : Base { System.Type Model => typeof(§Widget); }
}",
        &[],
        &[&[("App.cs", 1), ("App.cs", 3)]],
    );
}

#[test]
fn base_lists_apply_across_partial_declarations_and_enclosing_scopes() {
    let other = "namespace N;
class Base<T> {
    public class Item {}
    public static int Price() => 1;
}
partial class Panel<T> : Base<T> {}";
    best_matches(
        "namespace N;
class Item {}
partial class Panel<T> {
    class Child { §Item item; int Cost() => §Price(); }
}",
        &[
            ("Other.cs", other),
            (
                "Globals.cs",
                "global using static Defaults;
static class Defaults { public static int Price() => 2; }",
            ),
        ],
        &[
            &[("App.cs", 2), ("Other.cs", 3)],
            &[("Other.cs", 4), ("Globals.cs", 2)],
        ],
    );
    check(
        "namespace N;
partial class Panel<T> { public new class Item {} §Item item; }
class Panel { class Item {} class Child { §Item item; } }",
        &[("Other.cs", other)],
        &[&[("App.cs", 2)], &[("App.cs", 3)]],
    );
}

#[test]
fn static_imports_do_not_turn_extensions_or_wrong_arities_into_calls() {
    best_matches(
        "using static Defaults;
namespace App {
    using static Local;
    class Program {
        int Cost() => §Discount(1) + §Price<int>() + §Fee();
    }
}",
        &[(
            "Lib.cs",
            "static class Defaults {
    public static int Discount(int x) => x;
    public static int Price<T>() => 1;
    public static int Fee() => 2;
}
static class Local {
    public static int Discount(this int x) => 3;
    public static int Price() => 4;
    public class Fee {}
}",
        )],
        &[&[("Lib.cs", 2)], &[("Lib.cs", 3)], &[("Lib.cs", 4)]],
    );
}

#[test]
fn a_base_type_reference_does_not_inherit_methods_or_constructors() {
    check(
        "class Derived : §Base { bool Check(object x) => x is §Widget; }",
        &[(
            "Other.cs",
            "class Base {}
class Widget { public Widget() {} }
class Other { void Base() {} }",
        )],
        &[&[("Other.cs", 1)], &[("Other.cs", 2)]],
    );
}
