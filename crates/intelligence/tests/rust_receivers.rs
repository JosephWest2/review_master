//! A method name alone never establishes the type of a Rust receiver.
use rvw_intelligence::{
    Grammar,
    navigation::{Answer, Badge, Index, Kind, Symbols},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn parse(source: &str) -> Arc<Symbols> {
    Grammar::Rust
        .symbols(source, Instant::now() + Duration::from_secs(3))
        .unwrap()
        .into()
}

fn index(files: &[(&str, &str)]) -> Index {
    let mut index = Index::default();
    for &(path, source) in files {
        index.insert(path.into(), parse(source), false);
    }
    index
}

// Exercise the exact same occurrence through the file links and explicit lookup.
fn check(index: &Index, path: &str, source: &str, cases: &[Option<(&str, u32, &str)>]) {
    let mut count = 0;
    let links = index.links(path).collect::<Vec<_>>();
    for (i, line) in source.lines().enumerate() {
        for (offset, _) in line.match_indices(".respond") {
            let col = line[..offset].chars().count() as u32 + 2;
            let row = i as u32 + 1;
            let link = links
                .iter()
                .find(|l| l.span.line == row && l.span.columns[0] == col)
                .unwrap();
            let lookup = index.lookup(path, row, col);
            let context = || format!("{path}:{row}:{col} {line}\n{:?} / {lookup:?}", link.answer);
            if let Some((file, target_line, owner)) = cases[count] {
                for answer in [&lookup, &link.answer] {
                    let Answer::Jump { badge, target } = answer else {
                        panic!("{}", context())
                    };
                    assert_eq!(
                        *badge,
                        if file == path {
                            Badge::Scoped
                        } else {
                            Badge::Resolved
                        }
                    );
                    assert_eq!(
                        (target.path, target.span.line, target.container),
                        (file, target_line, Some(owner)),
                        "{}",
                        context()
                    );
                    assert_eq!(target.kind, Some(Kind::Method));
                    assert!(target.signature.unwrap().contains("fn respond("));
                }
            } else {
                assert!(matches!(link.answer, Answer::NameOnly), "{}", context());
                assert!(
                    matches!(lookup, Answer::Matches{badge: Badge::BestMatches, ref targets,..} if !targets.is_empty()),
                    "{}",
                    context()
                );
            }
            count += 1;
        }
    }
    assert_eq!(count, cases.len());
}

const DISPATCH: &str = "crates/service/src/handlers/dispatch.rs";
const STATE: &str = "crates/service/src/global_state.rs";
const CALL: &str = "use crate::{
    global_state::{GlobalState, Snapshot},
    types::Request,
};
pub(crate) struct Dispatcher<'a> {
    global_state: &'a mut GlobalState,
}
impl Dispatcher<'_> {
    fn handle<R>(&mut self, request: R) {
        if let Ok(response) = read(request) {
            self.global_state.respond(response);
        }
    }
}";
const IMPL: &str = "pub(crate) struct GlobalState;
impl GlobalState {
    /// Send a response to a waiting client.
    pub(crate) fn respond(&mut self, response: Response) {}
}";

#[test]
fn field_follows_the_import_at_its_declaration_and_shares_the_normal_link() {
    let mut idx = index(&[
        (
            "crates/service/src/lib.rs",
            "mod handlers { pub(crate) mod dispatch; } mod global_state; mod unrelated;",
        ),
        (DISPATCH, CALL),
        ("crates/other/src/global_state.rs", IMPL),
        ("crates/service/src/unrelated.rs", IMPL),
    ]);
    // The exact owner is absent, even though the method and type exist elsewhere.
    check(&idx, DISPATCH, CALL, &[None]);
    idx.insert(STATE.into(), parse(IMPL), true);
    check(&idx, DISPATCH, CALL, &[Some((STATE, 4, "GlobalState"))]);
    let Answer::Jump { target, .. } = idx.lookup(DISPATCH, 11, 31) else {
        panic!()
    };
    assert!(target.changed);
    assert_eq!(
        target.documentation,
        Some("Send a response to a waiting client.")
    );
    assert_eq!(target.span.columns, [19, 25]);
    assert!(
        matches!(idx.lookup(DISPATCH,11,20), Answer::Jump{target,..} if target.span.line == 6 && target.kind==Some(Kind::Field))
    );
    let Answer::Matches {
        badge: Badge::Syntactic,
        targets,
        ..
    } = idx.references(STATE, 4, 20, 0)
    else {
        panic!()
    };
    assert!(
        targets
            .iter()
            .any(|t| t.path == DISPATCH && t.span.line == 11)
    );
}

const LIB: &str = "src/lib.rs";
const MODELS: &str = "struct A;
impl A { fn respond(&self) {} }
struct B;
impl B { fn respond(&mut self) {} }
fn respond() {}
";
const A: Option<(&str, u32, &str)> = Some((LIB, 2, "A"));
const B: Option<(&str, u32, &str)> = Some((LIB, 4, "B"));

#[test]
fn explicit_receiver_shadowing_follows_the_binding_and_its_initializer() {
    let src = format!(
        "{MODELS}
fn run(x: &A, mut y: B) {{
    x.respond();
    y.respond();
    {{ let x: &mut B = init(x.respond()); x.respond(); }}
    let x = get();
    x.respond();
    let mut x: A = read();
    x.respond();
    let mut x: B = read();
    x.respond();
    let _ = |x| x.respond();
    let _ = |x: A| x.respond();
    for x in values {{ x.respond(); }}
    if let Some(x) = get() {{ x.respond(); }} else {{ x.respond(); }}
    match get() {{ Some(x) => x.respond(), _ => x.respond() }}
    let (x, _) = read();
    x.respond();
}}"
    );
    check(
        &index(&[(LIB, &src)]),
        LIB,
        &src,
        &[
            A, B, A, B, None, A, B, None, A, None, None, B, None, B, None,
        ],
    );
}

#[test]
fn unrelated_spelling_and_unsupported_bindings_stay_lists() {
    for sample in [
        "fn run(x: Unknown) { x.respond(); }",
        "fn run(x: external::A) { x.respond(); }",
        "fn run(x: crate::missing::A) { x.respond(); }",
        "fn run(x: &dyn A) { x.respond(); }",
        "fn run(x: impl A) { x.respond(); }",
        "fn run(x: *const A) { x.respond(); }",
        "fn run(x: Wrapper<A>) { x.respond(); }",
        "fn run<A>(x: A) { x.respond(); }",
        "fn run() { let x = A::new(); x.respond(); }",
        "fn run(x: A) { let A { x }: A = read(); x.respond(); }",
        "fn run(x: A) { let (x,): (A,) = read(); x.respond(); }",
        "fn run(x: A) { let x: Alias = read(); x.respond(); } type Alias = B;",
        "fn run(x: A) { type A = B; let x: A = read(); x.respond(); }",
        "fn run(x: A) { fn inner() { x.respond(); } }",
        "fn run(x: A) { x.respond(1); }",
        "fn run(x: A) { (x.respond)(); }",
        "fn run(x: A) { make(x).respond(); }",
        "fn run(x: A) { let x = || {}; x.respond(); }",
        "fn run(x: A) { match y { Ok(x) | Err(x) => x.respond() } }",
        "fn run(X: A) { if let Some(X) = read() { X.respond(); } }",
        "fn run(X: A) { match y { Some(X) => X.respond(), _ => {} } }",
        "mod nested { pub fn run(x: A) { x.respond(); } }",
    ] {
        let src = format!("{MODELS}{sample}");
        check(&index(&[(LIB, &src)]), LIB, &src, &[None]);
    }
}

#[test]
fn the_declaration_must_be_an_unambiguous_inherent_instance_method() {
    for declarations in [
        "struct A; fn respond() {}",
        "impl A { fn respond(&self) {} }",
        "struct A; impl B { fn respond(&self) {} }",
        "struct A; impl A { fn respond() {} }",
        "struct A; impl Trait for A { fn respond(&self) {} }",
        "trait A { fn respond(&self); }",
        "type A = B; impl A { fn respond(&self) {} }",
        "struct A; impl external::A { fn respond(&self) {} }",
        "struct A; impl crate::missing::A { fn respond(&self) {} }",
        "struct A; impl &A { fn respond(&self) {} }",
        "struct A; impl A { fn respond(self: Box<Self>) {} }",
        "struct A; struct A; impl A { fn respond(&self) {} }",
        "struct A; impl A { fn respond(&self) {} fn respond(&self) {} }",
        "struct A; impl A { fn respond(&self) {} } impl A { fn respond(&self, v: V) {} }",
        "struct A; impl A { fn respond(&self) {} } impl Trait for A { fn respond(&self) {} }",
        "struct A; impl A { #[cfg(feature = \"extra\")] fn respond(&self) {} }",
        "struct A; mod other { struct A; impl A { fn respond(&self) {} } }",
        "struct A; impl A<u8> { fn respond(&self) {} }",
    ] {
        let src = format!("{declarations}\nfn run(x: A) {{ x.respond(); }}");
        check(&index(&[(LIB, &src)]), LIB, &src, &[None]);
    }
}

#[test]
fn qualified_owners_remain_distinct() {
    let lib = "mod a; mod b; mod caller;
use crate::a::A;
fn run(x: &A, y: &crate::b::A, z: &crate::third::A) {
    x.respond();
    y.respond();
    z.respond();
    let y: self::a::A = read();
    y.respond();
}";
    let decl = "pub struct A;\nimpl A { pub fn respond(&self) {} }";
    let a = Some(("src/a.rs", 2, "A"));
    let b = Some(("src/b/mod.rs", 2, "A"));
    let caller = "use super::a::A;\nfn run(x: A) { x.respond(); }";
    let idx = index(&[
        (LIB, lib),
        ("src/a.rs", decl),
        ("src/b/mod.rs", decl),
        ("src/caller.rs", caller),
    ]);
    check(&idx, LIB, lib, &[a, b, None, a]);
    check(&idx, "src/caller.rs", caller, &[a]);
}

#[test]
fn unknown_ambiguous_and_truncated_imports_do_not_supply_an_owner() {
    let declarations = "pub struct A; impl A { pub fn respond(&self) {} }";
    for uses in [
        "use crate::missing::A;",
        "use external::A;",
        "use crate::a::*;",
        "use crate::a::A; use crate::b::A;",
        "use crate::a::A; use crate::missing::A;",
        "use crate::a::A; use external::{B as A};",
        "use crate::a::A; use external::{sub::{B as A}};",
        "use crate::a::A; type A = B;",
        "use crate::a::A; struct A;",
        "use crate::a::A; mod a { pub struct A; }",
        "#[path = \"other.rs\"] mod a; use crate::a::A;",
    ] {
        let src = format!("mod a; mod b; {uses}\nfn run(x: A) {{ x.respond(); }}");
        let idx = index(&[
            (LIB, &src),
            ("src/a.rs", declarations),
            ("src/b.rs", declarations),
        ]);
        check(&idx, LIB, &src, &[None]);
    }
    let src = "mod a; use crate::a::A; fn run(x: A) { x.respond(); }";
    let mut idx = index(&[(LIB, src), ("src/a.rs", declarations)]);
    idx.incomplete = true;
    check(&idx, LIB, src, &[None]);
    idx.incomplete = false;
    idx.insert("src/a/mod.rs".into(), parse(declarations), false);
    check(&idx, LIB, src, &[None]);
    let imports = "mod a; use crate::a::A;\n";
    for tail in [
        "use other::A;".to_string(),
        format!("use other::{{{}A}};", " ".repeat(8200)),
    ] {
        let src = format!("{imports}{tail}\nfn run(x: A) {{ x.respond(); }}");
        check(
            &index(&[(LIB, &src), ("src/a.rs", declarations)]),
            LIB,
            &src,
            &[None],
        );
    }
}

#[test]
fn a_qualified_impl_must_name_the_same_concrete_declaration() {
    let src = "mod a; mod b; mod impls;
fn run(x: a::A, y: crate::b::A, z: third::A) {
    x.respond();
    y.respond(1);
    z.respond();
}";
    let owners = "pub struct A;";
    let impls = "impl crate::a::A { pub fn respond(&self) {} }
impl crate::b::A { pub fn respond(&self, n: i32) {} }";
    let idx = index(&[
        (LIB, src),
        ("src/a.rs", owners),
        ("src/b.rs", owners),
        ("src/impls.rs", impls),
    ]);
    check(
        &idx,
        LIB,
        src,
        &[
            Some(("src/impls.rs", 1, "A")),
            Some(("src/impls.rs", 2, "A")),
            None,
        ],
    );
}

#[test]
fn ambiguous_owners_or_competing_impls_anywhere_in_the_same_crate_are_not_guesses() {
    let src = "mod a; use crate::a::A; fn run(x: A) { x.respond(); }";
    let decl = "pub struct A; impl A { pub fn respond(&self) {} }";
    for other in [
        "use crate::a::A; impl A { pub fn respond(&self) {} }",
        "use crate::a::A; impl Trait for A { fn respond(&self) {} }",
        "impl crate::a::A { pub fn respond(&self, x: i32) {} }",
        "impl Trait for crate::a::A { fn respond(&self) {} }",
        "use crate::a::A; #[cfg(unix)] impl A { fn respond(&self) {} }",
    ] {
        check(
            &index(&[(LIB, src), ("src/a.rs", decl), ("src/other.rs", other)]),
            LIB,
            src,
            &[None],
        );
    }
    // A qualified owner cannot be supplied by a conventional namesake behind
    // an alias, a redirect or a re-export in its parent module.
    for root in [
        "use crate::real as a;",
        "#[path = \"real.rs\"] mod a;",
        "mod a { pub struct A; }",
    ] {
        let sibling = "use super::a::A; fn run(x: A) { x.respond(); }";
        let idx = index(&[(LIB, root), ("src/caller.rs", sibling), ("src/a.rs", decl)]);
        check(&idx, "src/caller.rs", sibling, &[None]);
    }
}

#[test]
fn field_owner_and_type_use_their_own_scopes() {
    let src = format!(
        "{MODELS}
struct Local<'a> {{ value: &'a A }}
struct Foreign {{ value: B }}
impl Local<'_> {{
    fn run(&self, b: &mut Foreign) {{
        use crate::other::B as A;
        self.value.respond();
        b.value.respond();
        let b = get();
        b.value.respond();
    }}
}}
impl missing::Local<'_> {{ fn wrong(&self) {{ self.value.respond(); }} }}
impl Foreign {{ fn wrong() {{ self.value.respond(); }} }}"
    );
    check(&index(&[(LIB, &src)]), LIB, &src, &[A, B, None, None, None]);
}

#[test]
fn neither_candidate_limits_nor_a_shared_parse_across_snapshots_prove_a_jump() {
    let source = "mod a; fn run(x: crate::a::A) { x.respond(); }";
    let blob = parse(source);
    let mut one = Index::default();
    let mut two = Index::default();
    one.insert(LIB.into(), blob.clone(), false);
    two.insert(LIB.into(), blob, false);
    one.insert("src/a.rs".into(), parse(MODELS), true);
    two.insert(
        "src/a.rs".into(),
        parse("struct B; impl B { fn respond(&self) {} }"),
        true,
    );
    check(&one, LIB, source, &[Some(("src/a.rs", 2, "A"))]);
    check(&two, LIB, source, &[None]);
    for i in 0..80 {
        one.insert(format!("src/file_{i}.rs"), parse("fn respond() {}"), false);
    }
    one.insert(
        "src/last.rs".into(),
        parse("impl crate::a::A { fn respond(&self) {} }"),
        false,
    );
    check(&one, LIB, source, &[None]);
    assert!(matches!(
        one.lookup(LIB, 1, 36),
        Answer::Matches {
            truncated: true,
            ..
        }
    ));
}

#[test]
fn a_local_use_can_hide_a_value_or_the_module_in_a_type_path() {
    let src = format!(
        "{MODELS}
mod model;
fn f(x: A) {{
    {{ use crate::globals::item as x; x.respond(); }}
    {{ use crate::{{globals::{{item as x}}}}; x.respond(); }}
    {{ use crate::other as model; let y: model::A = get(); y.respond(); }}
    x.respond();
}}"
    );
    check(
        &index(&[(LIB, &src), ("src/model.rs", MODELS)]),
        LIB,
        &src,
        &[None, None, None, A],
    );
}

#[test]
fn ambiguous_and_unrelated_crate_roots_do_not_supply_a_type() {
    let src = "use crate::a::A; fn run(x: A) { x.respond(); }";
    for (path, root) in [
        ("src/bin/helper.rs", "mod a;"),
        ("src/bin/helper/main.rs", "mod a;"),
        ("src/caller.rs", "use crate::{real::{thing as a}};"),
    ] {
        let idx = index(&[(LIB, root), (path, src), ("src/a.rs", MODELS)]);
        check(&idx, path, src, &[None]);
    }
    let caller = "use super::a::A; fn run(x: A) { x.respond(); }";
    let idx = index(&[
        (LIB, "mod a;"),
        ("src/main.rs", "mod a;"),
        ("src/caller.rs", caller),
        ("src/a.rs", MODELS),
    ]);
    check(&idx, "src/caller.rs", caller, &[None]);
    // The same model.rs included by two crate roots declares two types.
    let lib = "mod model; fn check(x: model::A) { x.respond(); }";
    let main = "mod model; impl model::A { pub fn respond(&self) {} } fn main() {}";
    uncertain(
        &[
            (LIB, lib),
            ("src/main.rs", main),
            ("src/model.rs", "pub struct A;"),
        ],
        LIB,
        1,
    );
}

#[test]
fn rust_receiver_facts_do_not_grow_each_name_in_the_index() {
    // On the 49,315-file workload, a word per name would exceed the index cap.
    // Leave untyped calls on the ordinary path without a second table entry.
    let source = format!("fn send() {{\n{}}}", "    x.respond();\n".repeat(2047));
    let symbols = parse(&source);
    assert_eq!(symbols.len(), 4095);
    let bytes = symbols.estimated_bytes();
    assert!(bytes <= 512 + 4096 * 104 + 1024, "{bytes} bytes");
}

#[test]
fn check_an_impls_imports_even_when_the_call_has_an_explicit_path() {
    let caller = "mod model; mod methods; fn call(x: crate::model::A) { x.respond(); }";
    let model = "pub struct A;";
    let expected = Some(("src/methods.rs", 2, "A"));
    for (other, result) in [
        ("use crate::model::A;", expected),
        ("use crate::model::A; struct A;", None),
        ("use crate::model::A; type A = Other;", None),
        ("use crate::model::A; use crate::other::A;", None),
    ] {
        let methods = format!("{other}\nimpl A {{ pub fn respond(&self) {{}} }}");
        let idx = index(&[
            (LIB, caller),
            ("src/model.rs", model),
            ("src/methods.rs", &methods),
        ]);
        check(&idx, LIB, caller, &[result]);
    }
}

#[test]
fn raw_identifiers_and_aliases_can_hide_or_duplicate_a_declaration() {
    for code in [
        "fn f(x: A) { let r#x: B = get(); x.respond(); }",
        "fn f(r#x: A) { let x: B = get(); r#x.respond(); }",
        "fn f() { type r#A = B; let x: A = get(); x.respond(); }",
        "fn f() { use other::B as r#A; let x: A = get(); x.respond(); }",
        "struct D { x: A, r#x: B } impl D { fn f(&self) { self.x.respond(); } }",
        "impl r#A { fn respond(&self) {} } fn f(x: A) { x.respond(); }",
        "impl A { fn r#respond(&self) {} } fn f(x: A) { x.respond(); }",
        "mod A; fn f(x: A) { x.respond(); }",
        "fn f() { mod A; let x: A = get(); x.respond(); }",
        "type Alias = A; impl Alias { fn respond(&self) {} } fn f(x: A) { x.respond(); }",
        "use crate::A as Alias; impl Alias { fn respond(&self) {} } fn f(x: A) { x.respond(); }",
        "use crate::{A as Alias}; impl Alias { fn respond(&self) {} } fn f(x: A) { x.respond(); }",
        "type Alias=A; type Alt=Alias; impl Alt { fn respond(&self) {} } fn f(x: A) { x.respond(); }",
        "use crate::A as Alias; impl crate::Alias { fn respond(&self) {} } fn f(x: A) { x.respond(); }",
        "use crate::A as Alias; use crate::Alias as Alt; impl Alt { fn respond(&self) {} } fn f(x: A) { x.respond(); }",
    ] {
        let src = format!("{MODELS}{code}");
        check(&index(&[(LIB, &src)]), LIB, &src, &[None]);
    }
}

#[test]
fn a_trait_method_on_a_different_imported_owner_does_not_hide_a_declaration() {
    let model = "pub struct A; pub struct B;\nimpl A { pub fn respond(&self) {} }";
    for (import, owner) in [("B", "B"), ("B as Other", "Other")] {
        let src = format!(
            "mod model; use crate::model::{{A, {import}}};
impl Trait for {owner} {{ fn respond(&self) {{}} }}
fn run(a: A) {{ a.respond(); }}"
        );
        check(
            &index(&[(LIB, &src), ("src/model.rs", model)]),
            LIB,
            &src,
            &[Some(("src/model.rs", 2, "A"))],
        );
    }
}

#[test]
fn macro_patterns_can_hide_a_typed_binding_in_the_enclosing_scope() {
    let src = format!(
        "{MODELS}
fn f(x: A) {{
    let y = read!();
    x.respond();
    {{ let bind!(x) = y; x.respond(); }}
    x.respond();
    if let Some(bind!(x)) = read() {{ x.respond(); }}
}}
fn g(x: A) {{ x.respond(); }}"
    );
    check(&index(&[(LIB, &src)]), LIB, &src, &[A, None, A, None, A]);
}

#[test]
fn an_impl_using_a_type_alias_in_another_module_can_compete() {
    let source = "mod methods; struct A; type Alias = A;
impl A { fn respond(&self) {} }
fn f(x: A) { x.respond(); }";
    for methods in [
        "use crate::Alias; impl Alias { fn respond(&self) {} }",
        "impl crate::Alias { fn respond(&self) {} }",
        "use crate::Alias as Alt; impl Alt { fn respond(&self) {} }",
    ] {
        let idx = index(&[(LIB, source), ("src/methods.rs", methods)]);
        check(&idx, LIB, source, &[None]);
    }
}

// Check that rejecting the shortcut leaves the original list intact, even on
// a side with a skipped Rust file in an unrelated tree.
fn uncertain(files: &[(&str, &str)], path: &str, candidates: usize) {
    let source = files.iter().find(|(p, _)| *p == path).unwrap().1;
    let (row, line) = source
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains(".respond"))
        .unwrap();
    let column = line.find(".respond").unwrap() as u32 + 2;
    let mut idx = index(files);
    for gap in [false, true] {
        if gap {
            idx.incomplete = true;
            idx.finish_rust_sources(&["tests/gap.rs"]);
        }
        check(&idx, path, source, &[None]);
        let Answer::Matches {
            targets, truncated, ..
        } = idx.lookup(path, row as u32 + 1, column)
        else {
            unreachable!()
        };
        assert!(!truncated);
        assert_eq!(targets.len(), candidates, "{targets:?}");
    }
}

const INHERENT: &str = "pub struct A; impl A { pub fn respond(&mut self) -> u8 { 1 } }";
const CHECK: &str = "pub fn check(mut x: A) { let _: bool = x.respond(); }";

#[test]
fn a_default_or_blanket_trait_method_can_win_before_a_mutable_inherent_method() {
    let default = "trait T { fn respond(&self) -> bool { true } }";
    let blanket = "impl<V> T for V { fn respond(&self) -> bool { true } }";
    for (implementation, count) in [("impl T for A {}", 2), (blanket, 3)] {
        let lib = format!("{INHERENT}\n{default}\n{implementation}\n{CHECK}");
        uncertain(&[(LIB, &lib)], LIB, count);
    }
    // A trait imported from outside the snapshot supplies no local definition.
    let lib = format!("{INHERENT}\nuse ext::T; {blanket}\n{CHECK}");
    uncertain(&[(LIB, &lib)], LIB, 2);
}

#[test]
fn an_impl_through_a_reexport_cannot_be_excluded_by_its_spelling() {
    for (declaration, count) in [
        ("trait T { fn respond(&self) -> bool { true } }", 3),
        ("use ext::T;", 2),
    ] {
        let lib = format!("{INHERENT}\n{declaration} mod link; mod other;\n{CHECK}");
        for owner in ["Alias", "crate::link::Alias"] {
            let other = format!(
                "use crate::link::Alias;
                impl crate::T for {owner} {{ fn respond(&self) -> bool {{ true }} }}"
            );
            uncertain(
                &[
                    (LIB, &lib),
                    ("src/link.rs", "pub use crate::A as Alias;"),
                    ("src/other.rs", &other),
                ],
                LIB,
                count,
            );
        }
    }
}

#[test]
fn the_first_segment_of_a_qualified_type_must_be_visible_at_the_annotation() {
    let model = "pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }";
    let lib = "pub struct B; impl B { pub fn respond(&self) -> bool { true } } mod model;";
    for scope in [
        "mod model { pub type A = crate::B; }",
        "mod model { pub use crate::B as A; }",
        "mod r#model { pub type A = crate::B; }",
        "type model = Provider;",
    ] {
        let src = format!(
            "{lib}
            fn check() {{ {{ {scope} let x: model::A = B; x.respond(); }}
            let x: model::A = model::A; x.respond(); }}"
        );
        check(
            &index(&[(LIB, &src), ("src/model.rs", model)]),
            LIB,
            &src,
            &[None, Some(("src/model.rs", 1, "A"))],
        );
    }
    for declaration in [
        "fn check<model: Family>(x: model::A) { x.respond(); }",
        "fn check<model: Family>() { let x: model::A = get(); x.respond(); }",
        "impl<model: Family> C<model> { fn check(x: model::A) { x.respond(); } }",
    ] {
        let src = format!("{lib}\n{declaration}");
        uncertain(&[(LIB, &src), ("src/model.rs", model)], LIB, 2);
    }
}

#[test]
fn module_edges_matter_for_competitors_even_outside_the_nearest_src_directory() {
    let other = "impl crate::T for crate::A { fn respond(&self) -> bool { true } }";
    for (declaration, path) in [
        ("mod src;", "src/src/mod.rs"),
        (
            "#[path = \"../shared/extra.rs\"] mod extra;",
            "shared/extra.rs",
        ),
        (
            "#[r#path = \"../shared/extra.rs\"] mod extra;",
            "shared/extra.rs",
        ),
        (
            "#[cfg_attr(unix, path = \"../shared/extra.rs\")] mod extra;",
            "shared/extra.rs",
        ),
    ] {
        let lib = format!("{INHERENT}\nuse ext::T; {declaration}\n{CHECK}");
        uncertain(&[(LIB, &lib), (path, other)], LIB, 2);
        let mut idx = index(&[(LIB, &lib)]);
        idx.incomplete = true;
        idx.finish_rust_sources(&[path]);
        check(&idx, LIB, &lib, &[None]);
    }
    let lib = format!("{INHERENT}\nuse ext::T; mod src;\n{CHECK}");
    uncertain(&[("lib.rs", &lib), ("src/mod.rs", other)], "lib.rs", 2);
    let mut idx = index(&[("lib.rs", &lib)]);
    idx.incomplete = true;
    idx.finish_rust_sources(&["src/mod.rs"]);
    check(&idx, "lib.rs", &lib, &[None]);
}

#[test]
fn a_redirected_or_unattached_caller_cannot_establish_super_from_its_directory() {
    let caller = "use super::model::A; fn check(x: A) { let _: bool = x.respond(); }";
    let path = "src/wrong/caller.rs";
    for extra in ["#[path = \"wrong/caller.rs\"] mod caller;", ""] {
        let lib = format!("mod model; mod wrong; {extra}");
        uncertain(
            &[
                (LIB, &lib),
                (
                    "src/model.rs",
                    "pub struct A; impl A { pub fn respond(&self) -> bool { true } }",
                ),
                ("src/wrong/mod.rs", "pub mod model;"),
                (path, caller),
                (
                    "src/wrong/model.rs",
                    "pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                ),
            ],
            path,
            2,
        );
    }
}

#[test]
fn the_winning_impl_needs_an_unconditional_path_from_the_crate_root() {
    let model = "pub struct B; impl B { pub fn respond(&self) -> bool { true } }
        pub struct A; impl std::ops::Deref for A {
            type Target = B; fn deref(&self) -> &B { &B }
        }";
    let extra = "impl crate::model::A { pub fn respond(&self) -> u8 { 1 } }";
    for (declaration, path) in [
        ("#[cfg(any())] mod extra;", "src/extra.rs"),
        ("", "src/extra.rs"),
        (
            "#[cfg(any())] mod inner { mod extra; }",
            "src/inner/extra.rs",
        ),
        (
            "mod inner { #[cfg(any())] mod extra; }",
            "src/inner/extra.rs",
        ),
    ] {
        let lib = format!(
            "mod model; {declaration}
            pub fn check(x: model::A) {{ let _: bool = x.respond(); }}"
        );
        uncertain(
            &[(LIB, &lib), ("src/model.rs", model), (path, extra)],
            LIB,
            2,
        );
    }
    let lib = "mod model; mod extra; pub fn check(x: model::A) { let _: bool = x.respond(); }";
    for attr in ["#![cfg(any())]", "#![cfg_attr(unix, cfg(any()))]"] {
        let conditional = format!("{attr}\n{extra}");
        uncertain(
            &[
                (LIB, lib),
                ("src/model.rs", model),
                ("src/extra.rs", &conditional),
            ],
            LIB,
            2,
        );
    }
    let active = format!("#![cfg_attr(unix, allow(dead_code))]\n{extra}");
    let lib = "mod model; mod extra; fn check(x: model::A) { x.respond(); }";
    check(
        &index(&[
            (LIB, lib),
            ("src/model.rs", model),
            ("src/extra.rs", &active),
        ]),
        LIB,
        lib,
        &[Some(("src/extra.rs", 2, "A"))],
    );
}

#[test]
fn a_sibling_declaration_cannot_connect_a_detached_inline_child() {
    let source = "mod outer { mod inner {} mod extra; }
        struct A; fn check(x: A) { x.respond(); }";
    let path = "src/outer/inner/extra.rs";
    let implementation = "impl crate::A { pub fn respond(&self) {} }";
    let files = |lib| {
        index(&[
            (LIB, lib),
            (path, implementation),
            ("src/outer/extra.rs", ""),
        ])
    };
    check(&files(source), LIB, source, &[None]);
    let connected = source.replace("inner {}", "inner { mod extra; }");
    check(&files(&connected), LIB, &connected, &[Some((path, 1, "A"))]);
}

#[test]
fn a_statement_macro_can_rebind_a_passed_identifier_in_its_block() {
    let src = format!(
        "{MODELS}
macro_rules! replace {{ ($id:ident $(, $value:expr)?) => {{ let $id: B = B; }} }}
macro_rules! wrapped {{ (wrap!($id:ident), $value:expr) => {{ let $id: B = B; }} }}
fn check(x: A) {{
    let _ = read!(x);
    let _ = read!(wrap!(x), || {{}});
    tracing::debug!(?params);
    x.respond();
    {{ replace!(x); x.respond(); }}
    {{ replace! {{x}} x.respond(); }}
    {{ replace!(r#x); x.respond(); }}
    {{ replace!((x)); x.respond(); }}
    {{ replace!(x, || {{}}); x.respond(); }}
    {{ wrapped!(wrap!(x), || {{}}); x.respond(); }}
    x.respond();
    replace!(x);
    x.respond();
}}
fn next(x: A) {{ x.respond(); }}"
    );
    check(
        &index(&[(LIB, &src)]),
        LIB,
        &src,
        &[A, None, None, None, None, None, None, A, None, A],
    );
}

#[test]
fn repeated_calls_recheck_scope_owner_method_and_argument_count() {
    let lib = "mod a; mod b;
        fn send(x: a::A, y: b::A) {
            x.respond(); y.respond(); x.respond(1); x.finish();
            { let x: b::A = y; x.respond(); }
            x.respond(); let x = get(); x.respond();
        }";
    let decl = "pub struct A; impl A { pub fn respond(&self) {}
        pub fn finish(&self) {} }";
    let a = Some(("src/a.rs", 1, "A"));
    let b = Some(("src/b.rs", 1, "A"));
    let idx = index(&[(LIB, lib), ("src/a.rs", decl), ("src/b.rs", decl)]);
    check(&idx, LIB, lib, &[a, b, None, b, a, None]);
    let col = lib.lines().nth(2).unwrap().find("finish").unwrap() as u32 + 1;
    for offset in [0, 5] {
        let link = idx
            .links_from(LIB, offset)
            .find(|l| l.span.line == 3 && l.span.columns[0] == col)
            .unwrap();
        assert!(
            matches!(link.answer, Answer::Jump {target,..} if target.path == "src/a.rs" && target.span.line == 2)
        );
    }
}

#[test]
fn local_declarations_in_a_standalone_file_need_no_invented_module_edges() {
    let path = "sample.rs";
    let src = format!("{MODELS}fn run(x: A) {{ x.respond(); }}");
    check(&index(&[(path, &src)]), path, &src, &[Some((path, 2, "A"))]);
    let caller = "use crate::model::A; fn run(x: A) { x.respond(); }";
    check(
        &index(&[(path, caller), ("model.rs", MODELS)]),
        path,
        caller,
        &[None],
    );
}

fn repeated_typed_calls(trials: usize) -> Vec<Duration> {
    let mut sinks = String::new();
    for i in 0..64 {
        sinks.push_str(&format!(
            "pub struct Sink{i}(pub u32);
impl Sink{i} {{
    pub fn emit(&mut self, value: u32) {{
        self.0 += value;
    }}
}}

"
        ));
    }
    let mut src = String::from("mod sinks;\n\n");
    for k in 0..98 {
        src.push_str(&format!(
            "pub fn submit_{k}(sink: &mut sinks::Sink{}) {{\n",
            k % 64
        ));
        for i in 0..48 {
            src.push_str(&format!("    sink.emit({});\n", 10000 * k + i));
        }
        src.push_str("}\n\n");
    }
    assert_eq!(src.lines().count(), 5000);
    let idx = index(&[("lib.rs", &src), ("sinks.rs", &sinks)]);
    let mut times = vec![];
    for _ in 0..trials {
        let start = Instant::now();
        let links = std::hint::black_box(idx.links("lib.rs").collect::<Vec<_>>());
        times.push(start.elapsed());
        assert_eq!(links.len(), 9801);
        let mut methods = 0;
        for link in links {
            if let Answer::Jump { target, .. } = link.answer
                && target.kind == Some(Kind::Method)
            {
                assert_eq!(target.path, "sinks.rs");
                assert_eq!(target.span.line, 3 + (methods / 48 % 64) * 7);
                methods += 1;
            }
        }
        assert_eq!(methods, 4704);
    }
    times
}

#[test]
fn repeated_calls_across_64_owners_keep_their_targets() {
    repeated_typed_calls(1);
}

#[test]
#[ignore = "run alone in release mode to measure the 5,000-line resolution budget"]
fn repeated_typed_calls_resolve_within_the_file_budget() {
    let mut times = repeated_typed_calls(21);
    times.sort_unstable();
    eprintln!("median {:?}, p95 {:?}", times[10], times[19]);
    assert!(times[19] < Duration::from_millis(20), "{times:?}");
}
