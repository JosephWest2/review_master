use rvw_intelligence::{
    Grammar,
    navigation::{Answer, Badge, Index},
};
use std::time::{Duration, Instant};

fn check(source: &str, others: &[(&str, &str)], expected: &[&[(&str, u32)]]) {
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
    let mut expected = expected.iter();
    for (row, line) in source.lines().enumerate() {
        for (i, (offset, _)) in line.match_indices('§').enumerate() {
            let column = (line[..offset].chars().count() - i + 1) as u32;
            let result = index.lookup("App.cs", row as u32 + 1, column);
            let want = *expected.next().unwrap();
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
