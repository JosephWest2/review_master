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

#[test]
fn inherited_overloads_remain_candidates_for_bare_and_this_calls() {
    let render = &[("App.cs", 2), ("App.cs", 6)];
    let price = &[("App.cs", 3), ("App.cs", 7)];
    best_matches(
        "class Parent {
    public void Render() {}
    public void Price<T>() {}
}
class Child : Parent {
    public void Render(int amount) {}
    public void Price() {}
    void Run() {
        §Render(); this.§Render(); §Render(1);
        §Price<int>(); this.§Price<int>(); §Price();
        System.Action draw = this.§Render;
    }
}",
        &[],
        &[render, render, render, price, price, price, render],
    );
}

#[test]
fn inherited_overloads_survive_partial_and_nested_type_lookup() {
    let other = "namespace N;
class Parent<T> {
    public void Print(int value = 0) {}
    public static void Record<TValue>(TValue item) {}
}
partial class Panel<T> : Parent<T> {
    public void Print(double key) {}
}";
    let print = &[("App.cs", 3), ("Other.cs", 3), ("Other.cs", 7)];
    let record = &[("App.cs", 4), ("Other.cs", 4)];
    best_matches(
        "namespace N;
partial class Panel<T> {
    public void Print(string text) {}
    public static void Record() {}
    void Run() {
        §Print(); this.§Print(value: 1); base.§Print();
        Panel<T>.§Record(1);
    }
    class Child { void Run() { §Record(1); §Record<int>(1); } }
}",
        &[("Other.cs", other)],
        &[print, print, print, record, record, record],
    );
}

#[test]
fn explicit_method_arguments_cannot_bind_a_wrong_arity_in_an_inner_type() {
    best_matches(
        "class Outer {
    static void Price<T>() {}
    class Inner {
        static void Price<T, U>() {}
        void Run() { §Price<int>(); }
    }
}",
        &[],
        &[&[("App.cs", 2), ("App.cs", 4)]],
    );
}

#[test]
fn unopposed_methods_still_jump_in_derived_and_unrelated_types() {
    check(
        "class Parent { public void Paint() {} }
class Child : Parent {
    void Draw<T>(T value) {}
    void Run() { §Draw(1); this.§Draw<int>(1); }
}
class Draw { public Draw() {} }
class Other {
    void Paint(int x) {}
    void Run() { §Paint(1); this.§Paint(1); }
}",
        &[],
        &[
            &[("App.cs", 3)],
            &[("App.cs", 3)],
            &[("App.cs", 8)],
            &[("App.cs", 8)],
        ],
    );
}

#[test]
fn a_non_callable_member_does_not_rule_out_an_inherited_call() {
    best_matches(
        "class Parent {
    public void Label() {}
    public void Value() {}
}
class Child : Parent {
    new class Label {}
    new int Value => 2;
    void Run() { §Label(); this.§Value(); }
}",
        &[],
        &[&[("App.cs", 2)], &[("App.cs", 3)]],
    );
}

#[test]
fn this_can_use_an_extension_without_a_base_list() {
    let app = "class Canvas {
    public void Render(int n) {}
    void Run() {
        this.§Render();
        System.Action draw = this.§Render;
    }
}
static class Helpers {
    public static void Render(this Canvas source) {}
}";
    let both = &[("App.cs", 2), ("App.cs", 9)];
    best_matches(app, &[], &[both, both]);
    check(
        "class Canvas {
    public void §Render(int n) {}
    void Run() { this.§Render(1); §Render(1); }
}
static class Helpers { public static void Render(this Canvas source) {} }",
        &[],
        &[&[("App.cs", 2)], &[("App.cs", 2)], &[("App.cs", 2)]],
    );
}

#[test]
fn this_keeps_cross_file_extensions_when_argument_types_or_names_matter() {
    let helpers = "namespace Extras;
internal static class Helpers {
    internal static void Render(this Canvas source, string text) {}
    internal static void Print(this Canvas source, int copies = 1) {}
    internal static void Draw(this Canvas source, params int[] points) {}
}";
    let render = &[("App.cs", 3), ("Helpers.cs", 3)];
    let print = &[("App.cs", 4), ("Helpers.cs", 4)];
    let draw = &[("App.cs", 5), ("Helpers.cs", 5)];
    best_matches(
        "using Extras;
class Canvas {
    void Render(int n) {}
    void Print(string title) {}
    void Draw(string color) {}
    void Run(string text) {
        this.§Render(text); this.§Render(text: text);
        this.§Print(); this.§Print(copies: 2);
        this.§Draw(); this.§Draw(1); this.§Draw(1, 2);
    }
}",
        &[("Helpers.cs", helpers)],
        &[render, render, print, print, draw, draw, draw],
    );
}

#[test]
fn extension_lookup_does_not_change_bare_calls_or_pick_a_direct_overload() {
    let helpers = "static class Helpers {
    public static void Render(this Canvas source, string text) {}
    public static void Paint<T>(this Canvas source, T value) {}
}";
    best_matches(
        "class Canvas {
    void Render(int n) {}
    void Render(double n) {}
    void Run() { this.§Render(\"red\"); }
}",
        &[("Helpers.cs", helpers)],
        &[&[("App.cs", 2), ("App.cs", 3), ("Helpers.cs", 2)]],
    );
    check(
        "class Canvas {
    void Render(int n) {}
    void Paint<T, U>(T first) {}
    void Run() { §Render(1); this.§Paint<int, int>(1); }
}",
        &[("Helpers.cs", helpers)],
        &[&[("App.cs", 2)], &[("App.cs", 3)]],
    );
}

#[test]
fn an_impossible_argument_count_cannot_jump_even_with_no_indexed_extension() {
    best_matches(
        "class Canvas {
    void Render(int n) {}
    void Run() { this.§Render(); this.§Render(1, 2); }
}",
        &[],
        &[&[("App.cs", 2)], &[("App.cs", 2)]],
    );
}

#[test]
fn methods_in_an_extension_block_are_candidates_but_local_functions_are_not() {
    let helpers = "static class Helpers {
    extension(Canvas source) {
        public void Render(string text) {}
    }
}
class extension {
    public extension(Canvas source) { void Render(string text) {} }
}";
    let source = "class Canvas {
    void Render(int n) {}
    void Run() { this.§Render(\"red\"); }
}";
    best_matches(
        source,
        &[("Helpers.cs", helpers)],
        &[&[("App.cs", 2), ("Helpers.cs", 3)]],
    );
    check(
        &source.replace("\"red\"", "1"),
        &[(
            "Helpers.cs",
            &helpers.replace("public void Render(string text)", "public void Render()"),
        )],
        &[&[("App.cs", 2)]],
    );
}

#[test]
fn a_parameterless_instance_method_wins_without_argument_or_type_inference() {
    let helpers = "static class Helpers {
    public static void Render(this Canvas source) {}
}";
    check(
        "class Canvas {
    void Render() {}
    void Run() { this.§Render(); }
}",
        &[("Helpers.cs", helpers)],
        &[&[("App.cs", 2)]],
    );
    best_matches(
        "class Canvas {
    void Render<T>() {}
    void Run() { this.§Render(); }
}",
        &[("Helpers.cs", helpers)],
        &[&[("App.cs", 2), ("Helpers.cs", 2)]],
    );
}

#[test]
fn generic_extension_blocks_keep_their_methods_and_their_neighbours() {
    let app = r#"class Canvas<T> {
    public string Render(int n) => "direct";
    public string Print(int n) => "direct";
    public string Format(int n) => "direct";
    void Run() { this.§Render("a"); this.§Print("b"); this.§Format("c"); }
}"#;
    let block = r#"    extension<T>(Canvas<T> source) {
        public string Render(string value) => "block";
    }"#;
    let classic = r#"    public static string Print<T>(this Canvas<T> source, string value) => "classic";
    public static string Format<T>(this Canvas<T> source, params string[] values) => "params";"#;
    best_matches(
        app,
        &[
            ("Block.cs", &format!("static class Helpers {{\n{block}\n}}")),
            (
                "Classic.cs",
                &format!("static class Classic {{\n{classic}\n}}"),
            ),
        ],
        &[
            &[("App.cs", 2), ("Block.cs", 3)],
            &[("App.cs", 3), ("Classic.cs", 2)],
            &[("App.cs", 4), ("Classic.cs", 3)],
        ],
    );
    let together = format!("{app}\nstatic class Helpers {{\n{block}\n{classic}\n}}");
    best_matches(
        &together,
        &[],
        &[
            &[("App.cs", 2), ("App.cs", 9)],
            &[("App.cs", 3), ("App.cs", 11)],
            &[("App.cs", 4), ("App.cs", 12)],
        ],
    );
}

#[test]
fn escaped_identifiers_match_at_calls_and_declarations() {
    for (direct, call, extension) in [
        ("Open", "Open", "@Open"),
        ("@Open", "@Open", "Open"),
        ("@Open", "Open", "Open"),
        ("Open", "@Open", "Open"),
        ("Open", "Open", r"\u004Fpen"),
        ("Open", r"O\U00000070en", "Open"),
    ] {
        let app = format!(
            r#"class Grid {{
    public void {direct}(int n) {{}}
    void Run() {{ this.§{call}("file"); }}
}}"#
        );
        let helper = format!(
            "static class Helpers {{ public static void {extension}(this Grid g, string s) {{}} }}"
        );
        best_matches(
            &app,
            &[("Helpers.cs", &helper)],
            &[&[("App.cs", 2), ("Helpers.cs", 1)]],
        );
    }
    check(
        "class Grid {
    void @Open(int n) {}
    void Run() { this.§Open(1); this.@§Open(1); }
}",
        &[],
        &[&[("App.cs", 2)], &[("App.cs", 2)]],
    );
}

#[test]
fn multiple_extension_blocks_preserve_arity_and_direct_calls() {
    let helpers = r#"static class Helpers {
    public static void @Save<L,R>(this Grid<L,R> target, string name) {}
    extension<L,R>(Grid<L,R> target) {
        public void Trace(string text) {}
        public void Open(string text) {}
        public void Close() {}
    }
    extension<L,R>(Grid<L,R> source) {
        public void Read<U>(U value) {}
    }
}"#;
    let app = r#"class Grid<L,R> {
    void Trace(int n) {}
    void @Open(int n) {}
    void Save(int n) {}
    void Read<A,B,C>(int n) {}
    void Run() {
        this.§Trace("file"); this.@§Open("file"); this.§Open(1);
        this.§Save("file"); this.§Read<L,R,string>("file");
    }
}"#;
    best_matches(
        app,
        &[("Helpers.cs", helpers)],
        &[
            &[("App.cs", 2), ("Helpers.cs", 4)],
            &[("App.cs", 3), ("Helpers.cs", 5)],
            &[("App.cs", 3), ("Helpers.cs", 5)],
            &[("App.cs", 4), ("Helpers.cs", 2)],
            &[("App.cs", 5), ("Helpers.cs", 9)],
        ],
    );
    check(
        "class Grid<L,R> {
    void Close(int n) {}
    void Trace(int n) {}
    void Run() { this.§Close(1); §Trace(1); }
}",
        &[("Helpers.cs", helpers)],
        &[&[("App.cs", 2)], &[("App.cs", 3)]],
    );
}

#[test]
fn escaped_qualifiers_stay_distinct_from_keywords() {
    check(
        "using @global = Custom;
class Test {}
namespace Custom { public class Test {} }
class @this { public class Test {} }
class Program {
    class Test {}
    void Run() {
        _ = typeof(@global::§Test);
        _ = typeof(global::§Test);
        _ = typeof(@this.§Test);
    }
}",
        &[],
        &[&[("App.cs", 3)], &[("App.cs", 2)], &[("App.cs", 4)]],
    );
}

#[test]
fn extension_headers_are_not_method_names() {
    check(
        "static class Helpers {
    static void extension<T>() {}
    static void Run() { §extension<int>(); }
    // A constrained extension alongside the ordinary method.
    exten§sion /* parameters */ <T>(Canvas<T> c) where T : class {
        public void Read(string text) {}
    }
}
class Canvas<T> {}",
        &[],
        &[&[("App.cs", 2)], &[]],
    );
    best_matches(
        r#"class Canvas<T> where T : class {
    void Read(int n) {}
    void Run() { this.§Read("file"); }
}
static class Helpers {
#if ENABLED
    // A constrained extension.
    extension /* parameters */ <T>(Canvas<T> c) where T : class {
#if OTHER
        public void Read(string text) {}
#endif
    }
#endif
}"#,
        &[],
        &[&[("App.cs", 2), ("App.cs", 10)]],
    );
}

#[test]
fn simple_lambda_parameters_shadow_fields_only_inside_their_lambda() {
    let field = &[("App.cs", 2)][..];
    check(
        r#"class Settings {
    string value;
    string Current {
        get {
            System.Func<string,string> echo = value =>
                §value + this.§value;
            return echo(§value);
        }
        set {
            System.Func<string,string> echo = @value => { return §value; };
            this.§value = echo(§@value);
        }
    }
    string Change() {
        System.Func<string,string> first = v\u0061lue => §@value;
        System.Func<string,string> second = other => §value + §other;
        return first(second(§value));
    }
}"#,
        &[],
        &[
            &[("App.cs", 5)],
            field,
            field,
            &[("App.cs", 10)],
            field,
            &[],
            &[("App.cs", 15)],
            field,
            &[("App.cs", 16)],
            field,
        ],
    );
}

#[test]
fn nested_lambda_parameters_restore_the_enclosing_binding() {
    check(
        "class Example {
    string item;
    System.Func<string,string> Echo = item => {
        System.Func<string,string> inner = item =>
            §item;
        System.Func<string,string> capture = (string other) => §item + §other;
        return inner(§item);
    };
    string Read() => §item;
}",
        &[],
        &[
            &[("App.cs", 4)],
            &[("App.cs", 3)],
            &[("App.cs", 6)],
            &[("App.cs", 3)],
            &[("App.cs", 2)],
        ],
    );
}

#[test]
fn implicit_accessor_value_shadows_members_across_spellings() {
    for (member, incoming) in [
        ("value", "@value"),
        ("@value", "value"),
        ("value", r"v\u0061lue"),
    ] {
        let app = format!(
            r#"class Settings {{
    string {member};
    string Current {{
        get => §{incoming};
        set => this.§value = §{incoming};
    }}
    string Initial {{ init {{ this.§@value = §{incoming}; }} }}
    string this[int i] {{ set => this.value = §{incoming}; }}
    string Change(string value) => §{incoming};
    string Existing() => §{incoming};
}}"#
        );
        let field = &[("App.cs", 2)][..];
        check(
            &app,
            &[],
            &[field, field, &[], field, &[], &[], &[("App.cs", 9)], field],
        );
    }
    check(
        "class Settings {
    string value;
    string Current {
        set {
            System.Func<string,string> f = (string @value) => §value;
            this.§value = f(§@value);
        }
    }
}",
        &[],
        &[&[("App.cs", 5)], &[("App.cs", 2)], &[]],
    );
    check(
        "class Events {
    System.Action @value;
    event System.Action Changed {
        add { this.§value += §@value; }
        remove => this.§@value -= §value;
    }
}",
        &[],
        &[&[("App.cs", 2)], &[], &[("App.cs", 2)], &[]],
    );
}

#[test]
fn backing_field_keyword_depends_on_source_spelling_and_property_body() {
    check(
        r#"class Settings {
    string @field;
    string Current {
        get => §field;
        set => §field = value;
    }
    string Other => §field;
    string Explicit => §@field;
    string Qualified => this.§field;
    string Existing() => §field;
    string Local { get { string @field = ""; return §@field; } }
    string Escaped => §f\u0069eld;
}"#,
        &[],
        &[
            &[],
            &[],
            &[],
            &[("App.cs", 2)],
            &[("App.cs", 2)],
            &[("App.cs", 2)],
            &[("App.cs", 11)],
            &[("App.cs", 2)],
        ],
    );
}

#[test]
fn designated_locals_shadow_members_in_their_own_scopes() {
    let field = &[("App.cs", 3)][..];
    check(
        r#"using Number = System.Int32;
class Settings {
    int count;
    int Parse(string s) {
        if (!int.TryParse(s, out Number @count)) return -1;
        return §count + this.§count;
    }
    int Try(string s) {
        if (int.TryParse(s, out var count)) return §count;
        return 0;
    }
    int Test(object x) {
        if (x is int count && §count > 0) return §count;
        return -1;
    }
    int Pick(object x) => x switch {
        int count when §count > 0 => §count,
        string { Length: var count } => §count,
        _ => §count
    };
    int Pair() {
        var ((count, other), last) = ((1, 2), 3);
        return §count;
    }
    int Loop((int, int)[] pairs) {
        foreach (var (count, other) in pairs) { Use(§count); }
        foreach ((int count, int other) in pairs) Use(§count);
        return §count;
    }
    int Nested(object x) {
        System.Func<int> read = () => x is int count ? §count : 0;
        return read() + §count;
    }
}"#,
        &[],
        &[
            &[("App.cs", 5)],
            field,
            &[("App.cs", 9)],
            &[("App.cs", 13)],
            &[("App.cs", 13)],
            &[("App.cs", 17)],
            &[("App.cs", 17)],
            &[("App.cs", 18)],
            field,
            &[("App.cs", 22)],
            &[("App.cs", 26)],
            &[("App.cs", 27)],
            field,
            &[("App.cs", 31)],
            field,
        ],
    );
}

#[test]
fn query_locals_end_at_continuations_and_exclude_their_sources() {
    let field = &[("App.cs", 2)][..];
    check(
        r#"class Settings {
    int item;
    int[] items;
    void Pick() {
        var q = from @item in items
                where §item > 0
                let twice = §item * 2
                select §twice + this.§item into result
                select §result + §item;
        var r = from items in §items
                select §items;
        var s = from n in items
                join item in items on n equals §item into groupItems
                select (§groupItems, §item);
        Use(§item);
    }
}"#,
        &[],
        &[
            &[("App.cs", 5)],
            &[("App.cs", 5)],
            &[("App.cs", 7)],
            field,
            &[("App.cs", 8)],
            field,
            &[("App.cs", 3)],
            &[("App.cs", 10)],
            &[("App.cs", 13)],
            &[("App.cs", 13)],
            field,
            field,
        ],
    );
}

#[test]
fn declaration_expressions_use_the_scope_that_evaluates_the_source() {
    let field = &[("App.cs", 2)][..];
    check(
        r#"class Probe {
    int n;
    int Value { get; } = int.TryParse("7", out var n) ? §n : 0;
    int Read() => §n;
    int Each() {
        foreach (var x in Get(out var n)) Use(§n);
        return §n;
    }
    int From() {
        var q = from item in Get(out var n) select §n;
        return §n;
    }
    int Join() {
        var q = from item in items join x in Get(out var n) on item equals x select §n;
        return §n;
    }
    int Pattern((int,int) pair) {
        if (pair is var (n, other)) return §n;
        return 0;
    }
    int Unpack() {
        (int n, var other) = (2, 3);
        return §n + §other;
    }
}"#,
        &[],
        &[
            &[("App.cs", 3)],
            field,
            &[("App.cs", 6)],
            field,
            &[("App.cs", 10)],
            &[("App.cs", 10)],
            &[("App.cs", 14)],
            &[("App.cs", 14)],
            &[("App.cs", 18)],
            &[("App.cs", 22)],
            &[("App.cs", 22)],
        ],
    );
}

#[test]
fn join_keys_and_nested_queries_see_only_their_own_range_variables() {
    check(
        r#"class Probe {
    int first;
    int count;
    int[] items;
    void Test() {
        var q = from first in items
                join int count in items on §first equals §count + §first
                select §count + §first;
        var r = from item in items
                let xs = (from count in items select §count + §item)
                select §count + §item;
    }
}"#,
        &[],
        &[
            &[("App.cs", 6)],
            &[("App.cs", 7)],
            &[("App.cs", 2)],
            &[("App.cs", 7)],
            &[("App.cs", 6)],
            &[("App.cs", 10)],
            &[("App.cs", 9)],
            &[("App.cs", 3)],
            &[("App.cs", 9)],
        ],
    );
}

#[test]
fn competing_pattern_declarations_do_not_choose_a_branch_or_a_field() {
    check(
        r#"class Probe {
    int n;
    int Read(object o) {
        if (o is int n || o is long n)
            return §n;
        return 0;
    }
}"#,
        &[],
        &[&[("App.cs", 4), ("App.cs", 4)]],
    );
}

#[test]
fn sibling_initializers_and_query_keys_have_independent_locals() {
    let field = &[("App.cs", 2)][..];
    check(
        r#"class Probe {
    static int n;
    int a = int.TryParse("7", out var n) ? §n : 0, b = §n;
    void Test() {
        var q = from x in items
                group (int.TryParse(x, out var n) ? §n : 0) by §n;
        var r = from x in items
                orderby (int.TryParse(x, out var n) ? §n : 0), §n
                select §n;
    }
}"#,
        &[],
        &[
            &[("App.cs", 3)],
            field,
            &[("App.cs", 6)],
            field,
            &[("App.cs", 8)],
            field,
            field,
        ],
    );
}

#[test]
fn handler_parameters_and_filter_locals_end_with_the_catch_clause() {
    let problem = &[("App.cs", 3)][..];
    let count = &[("App.cs", 4)][..];
    check(
        r#"using System;
class Settings {
    Exception problem = new Exception("field");
    int count = 77;
    void Read() {
        try { throw new Exception("42"); }
        catch (Exception problem) when (int.TryParse(§problem.Message, out var count)) {
            Console.WriteLine(§problem.Message + §count);
        }
        catch (Exception problem) { Console.WriteLine(§problem.Message + §count); }
        finally { Console.WriteLine(§problem.Message + §count); }
        Console.WriteLine(§problem.Message + §count);
    }
}"#,
        &[],
        &[
            &[("App.cs", 7)],
            &[("App.cs", 7)],
            &[("App.cs", 7)],
            &[("App.cs", 10)],
            count,
            problem,
            count,
            problem,
            count,
        ],
    );
}

#[test]
fn resource_statements_and_declarations_have_different_endpoints() {
    let field = &[("App.cs", 3)][..];
    check(
        r#"using System.IO;
class Settings {
    MemoryStream stream = new MemoryStream();
    void Read() {
        using (var stream = new MemoryStream()) §stream.Flush();
        §stream.Flush();
        using (var stream = new MemoryStream()) {
            §stream.Flush();
            this.§stream.Flush();
        }
        §stream.Flush();
        {
            using var stream = new MemoryStream();
            §stream.Flush();
        }
        §stream.Flush();
    }
}"#,
        &[],
        &[
            &[("App.cs", 5)],
            field,
            &[("App.cs", 7)],
            field,
            field,
            &[("App.cs", 13)],
            field,
        ],
    );
}

#[test]
fn embedded_statements_and_anonymous_methods_keep_their_locals() {
    let field = &[("App.cs", 3)][..];
    check(
        r#"using System;
class Settings {
    int n = 77;
    void Read() {
        Action<int> show = delegate(int n) { Console.WriteLine(§n); };
        show(§n);
        lock (this) int.TryParse("4", out var n);
        Console.WriteLine(§n);
    }
    unsafe void Pin(int[] data) {
        fixed (int* n = data) Console.WriteLine(*§n);
        Console.WriteLine(§n);
    }
}"#,
        &[],
        &[&[("App.cs", 5)], field, field, &[("App.cs", 11)], field],
    );
}

#[test]
fn switch_local_lifetimes() {
    let field = &[("App.cs", 2)][..];
    check(
        r#"class Settings {
    int count, value, item, nested;
    void Run(object mode) {
        switch (mode) {
            case 0:
                var count = 3;
                int.TryParse("1", out var value);
                Use(§count, §value);
                break;
            case int item when §item > 0: {
                int nested = 1;
                Use(§item, §nested);
                break;
            }
            default:
                §count = 7;
                §value = 2;
                Use(§count, §value, §item, §nested);
                break;
        }
        Use(§count, §value);
    }
}"#,
        &[],
        &[
            &[("App.cs", 6)],
            &[("App.cs", 7)],
            &[("App.cs", 10)],
            &[("App.cs", 10)],
            &[("App.cs", 11)],
            &[("App.cs", 6)],
            &[("App.cs", 7)],
            &[("App.cs", 6)],
            &[("App.cs", 7)],
            field,
            field,
            field,
            field,
        ],
    );
}

#[test]
fn switch_local_function_lifetimes() {
    check(
        r#"class Settings {
    int Read() => 99;
    int Run(int mode) {
        switch (mode) {
            case 0:
                int Read() => 1;
                return §Read();
            case 1:
                return §Read();
        }
        return §Read();
    }
}"#,
        &[],
        &[&[("App.cs", 6)], &[("App.cs", 6)], &[("App.cs", 2)]],
    );
}
