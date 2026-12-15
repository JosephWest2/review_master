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
    check_method(index, path, source, "respond", cases);
}

fn check_method(
    index: &Index,
    path: &str,
    source: &str,
    name: &str,
    cases: &[Option<(&str, u32, &str)>],
) {
    let mut count = 0;
    let links = index.links(path).collect::<Vec<_>>();
    let member = format!(".{name}");
    for (i, line) in source.lines().enumerate() {
        for (offset, _) in line.match_indices(&member) {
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
                    assert!(target.signature.unwrap().contains(&format!("fn {name}(")));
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
    fn handle<R>(&mut self, request: R) { tracing::debug!(?request);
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

#[test]
fn an_exact_receiver_still_needs_a_visible_method() {
    let root = "mod handlers { pub(crate) mod dispatch; } mod global_state;";
    let caller = format!("use support::Reply;\n{CALL}");
    let dependency = "pub trait Reply { fn respond(&mut self, _: Response) {} }";
    for visibility in [
        "",
        "pub(self)",
        "pub(in crate::global_state)",
        "pub(crate)",
        "pub",
    ] {
        let state = IMPL.replace("pub(crate) fn", &format!("{visibility} fn"));
        let expected =
            matches!(visibility, "pub(crate)" | "pub").then_some((STATE, 4, "GlobalState"));
        let mut idx = index(&[
            ("crates/service/src/lib.rs", root),
            (DISPATCH, &caller),
            (STATE, &state),
        ]);
        let dep = "support/src/lib.rs";
        idx.incomplete = true;
        idx.finish_rust_sources(&[dep]);
        check(&idx, DISPATCH, &caller, &[expected]);
        idx.insert(dep.into(), parse(dependency), false);
        idx.incomplete = false;
        check(&idx, DISPATCH, &caller, &[expected]);
    }
}

#[test]
fn receiver_field_must_be_visible_before_following_its_declared_type() {
    let caller = "src/handlers/dispatch.rs";
    let src = "use crate::model::Dispatcher;
        impl Dispatcher { fn check(&self) { self.state.respond(); } }
        fn run(x: &Dispatcher) { x.state.respond(); }";
    for (visibility, visible) in [
        ("", false),
        ("pub(self)", false),
        ("pub(in crate::model)", false),
        ("pub(super)", true),
        ("pub(crate)", true),
        ("pub", true),
    ] {
        let model = format!(
            "pub struct A; impl A {{ pub fn respond(&self) -> u8 {{ 1 }} }}
             pub struct B; impl B {{ pub fn respond(&self) -> bool {{ true }} }}
             pub struct Dispatcher {{ {visibility} state: A, view: View }}
             pub struct View {{ pub state: B }}
             impl std::ops::Deref for Dispatcher {{
                 type Target = View; fn deref(&self) -> &View {{ &self.view }}
             }}
             fn local(x: &Dispatcher) {{ x.state.respond(); }}"
        );
        let path = "src/model.rs";
        let mut idx = index(&[
            (LIB, "mod model; mod handlers { mod dispatch; }"),
            (path, &model),
            (caller, src),
        ]);
        let direct = (path, 1, "A");
        for partial in [false, true] {
            idx.incomplete = partial;
            idx.finish_rust_sources(&["other/src/missing.rs"]);
            check(&idx, caller, src, &[visible.then_some(direct); 2]);
            check(&idx, path, &model, &[Some(direct)]);
        }
    }
}

#[test]
fn imported_macro_rules_can_hide_an_exact_receiver_through_an_alias() {
    let app = "app/src/lib.rs";
    let child = "app/src/child.rs";
    let src = "struct A; impl A { fn respond(&self) -> u8 { 1 } }
        pub struct B; impl B { pub fn respond(&self) -> bool { true } }
        fn run(x: &A) {
            { replace!(); x.respond(); }
            { x.respond(); replace!(); }
            x.respond();
        }";
    for attr in [
        "macro_use",
        "macro_use(replace)",
        "cfg_attr(all(), macro_use)",
    ] {
        let root = format!("#[{attr}] extern crate support; mod child;");
        let rule = "#[macro_export] macro_rules! give { () => { const x: crate::child::B = crate::child::B; } }
            pub use crate::give as replace;";
        let mut idx = index(&[(app, &root), (child, src)]);
        let dep = "support/src/lib.rs";
        for partial in [true, false] {
            idx.incomplete = partial;
            if partial {
                idx.finish_rust_sources(&[dep]);
            } else {
                idx.insert(dep.into(), parse(rule), false);
            }
            check(&idx, child, src, &[None, None, Some((child, 1, "A"))]);
        }
    }
}

#[test]
fn a_private_method_cannot_hide_a_derived_or_dereferenced_method() {
    let model = "#[derive(Clone)] pub struct A;
        impl A { fn clone(&self) -> u8 { 1 } fn respond(&self) -> u8 { 1 } }
        pub struct B;
        impl B { pub fn respond(&self) -> bool { true } }
        impl std::ops::Deref for A { type Target = B; fn deref(&self) -> &B { &B } }
        fn local(x: &A) { let _: u8 = x.respond(); }";
    let src = "mod model; fn check(x: &model::A) { let _: model::A = x.clone(); let _: bool = x.respond(); }";
    let idx = index(&[(LIB, src), ("src/model.rs", model)]);
    check_method(&idx, LIB, src, "clone", &[None]);
    check(&idx, LIB, src, &[None]);
    check(
        &idx,
        "src/model.rs",
        model,
        &[Some(("src/model.rs", 2, "A"))],
    );
}

#[test]
fn visibility_uses_module_ancestors_not_a_shared_directory_prefix() {
    let root = "mod state; mod statewide;";
    let model = "mod child; mod detail;
        pub struct A; impl A { fn respond(&self) {} }
        fn parent(x: &detail::B) { x.respond(); }";
    let child = "fn child(x: &super::A, y: &super::detail::B) { x.respond(); y.respond(); }";
    let detail = "pub struct B; impl B { pub(super) fn respond(&self) {} }";
    let other =
        "fn other(x: &crate::state::A, y: &crate::state::detail::B) { x.respond(); y.respond(); }";
    let idx = index(&[
        (LIB, root),
        ("src/state.rs", model),
        ("src/state/child.rs", child),
        ("src/state/detail/mod.rs", detail),
        ("src/statewide.rs", other),
    ]);
    let parent = Some(("src/state.rs", 2, "A"));
    let sibling = Some(("src/state/detail/mod.rs", 1, "B"));
    check(&idx, "src/state.rs", model, &[sibling]);
    check(&idx, "src/state/child.rs", child, &[parent, sibling]);
    check(&idx, "src/statewide.rs", other, &[None, None]);
}

const LIB: &str = "src/lib.rs";
const MODELS: &str = "pub struct A;
impl A { pub fn respond(&self) {} }
pub struct B;
impl B { pub fn respond(&mut self) {} }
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
mod other;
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
    let idx = index(&[(LIB, &src), ("src/other.rs", "pub struct B;")]);
    check(&idx, LIB, &src, &[A, B, None, None, None]);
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
fn grouped_self_imports_bind_the_identifier_even_when_the_path_contains_trivia() {
    for path in [
        "crate::inner::A::{self}",
        "crate::inner:: A::{self}",
        "crate::inner::\n A::{self}",
        "crate::inner::/* owner */A::{self}",
        "crate::{inner::/* owner */A::{self}}",
        "crate::inner:: r#A::{self}",
    ] {
        let src = format!(
            "pub struct A;
impl A {{ pub fn respond(&self) -> u8 {{ 1 }} }}
pub struct B;
impl B {{ pub fn respond(&self) -> bool {{ true }} }}
pub mod inner {{ pub type A = super::B; }}
pub fn before(x: &A) -> u8 {{ x.respond() }}
pub fn run() -> bool {{
    use {path};
    let x: &A = &B;
    x.respond()
}}
pub fn after(x: &A) -> u8 {{
    x.respond()
}}"
        );
        check(&index(&[(LIB, &src)]), LIB, &src, &[A, None, A]);
    }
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
macro_rules! debug {{ ($($args:tt)*) => {{ () }} }}
fn check(x: A) {{
    let _ = read!(x);
    let _ = read!(wrap!(x), || {{}});
    debug!(?params);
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

fn with_support_dependency(src: &str, support: &str) -> Index {
    let mut idx = index(&[("app/src/lib.rs", src), ("support/src/lib.rs", support)]);
    idx.rust_package(
        "app/Cargo.toml",
        Some("2024"),
        None,
        Some("app"),
        std::iter::empty(),
        [("support", "../support", false)].into_iter(),
    );
    idx.rust_package(
        "support/Cargo.toml",
        None,
        None,
        Some("support"),
        std::iter::empty(),
        std::iter::empty(),
    );
    idx
}

#[test]
fn imported_traits_can_win_at_an_earlier_receiver_step() {
    let app = "app/src/lib.rs";
    let dep = "support/src/lib.rs";
    let default = "pub trait T { fn respond(&self) -> bool { true } }";
    let implementation = "impl support::T for A {}";
    for import in [
        "use support::T;",
        "use support::T as _;",
        "use support::prelude::T;",
    ] {
        let src = format!("{INHERENT} {import} {implementation} {CHECK}");
        uncertain(&[(app, &src), (dep, default)], app, 2);
        // The dependency may be absent from the snapshot or unreadable.
        let mut idx = index(&[(app, &src)]);
        check(&idx, app, &src, &[None]);
        idx.incomplete = true;
        idx.finish_rust_sources(&[dep]);
        check(&idx, app, &src, &[None]);
    }

    let shared = INHERENT.replace("&mut self", "&self");
    let src = format!("{shared} use support::T; {implementation} fn test(x: A) {{ x.respond(); }}");
    check(&index(&[(app, &src), (dep, default)]), app, &src, &[None]);
    check(
        &with_support_dependency(&src, default),
        app,
        &src,
        &[Some((app, 1, "A"))],
    );
    let alias = format!(
        "{INHERENT} mod model; {implementation}
        fn check(mut x: A) {{ use model::T; let _: bool = x.respond();
            extern crate support as model; }}"
    );
    uncertain(
        &[
            (app, &alias),
            ("app/src/model.rs", "pub struct T;"),
            (dep, default),
        ],
        app,
        2,
    );

    let consuming = default
        .replace("T {", "T: Sized {")
        .replace("&self", "self");
    uncertain(&[(app, &src), (dep, &consuming)], app, 2);
    check(
        &with_support_dependency(&src, &consuming),
        app,
        &src,
        &[None],
    );
    let alternate = format!(
        "#[cfg(any())] {default} {} pub use U as T;",
        consuming.replace("trait T", "trait U")
    );
    uncertain(&[(app, &src), (dep, &alternate)], app, 3);

    // An unrelated dependency with the same method can't compete through
    // the import of a local struct.
    let src =
        format!("{INHERENT} mod model; use crate::model::B; fn run(mut a: A) {{ a.respond(); }}");
    let idx = index(&[
        (app, &src),
        ("app/src/model.rs", "pub struct B;"),
        (dep, default),
    ]);
    check(&idx, app, &src, &[Some((app, 1, "A"))]);

    // The borrow and the imports in scope both matter, even if a previous
    // call in the same file proved a target for this owner and spelling.
    let blanket = format!("{default} impl<V> T for V {{}}");
    let src = format!(
        "{INHERENT}
        fn test(x: &mut A, mut y: A) {{
            y.respond();
            {{ use support::T; x.respond(); y.respond(); x.respond(); }}
            y.respond();
        }}"
    );
    let hit = Some((app, 1, "A"));
    check(
        &index(&[(app, &src), (dep, &blanket)]),
        app,
        &src,
        &[hit, hit, None, hit, hit],
    );
}

#[test]
fn prelude_and_derived_methods_can_win_before_an_inherent_borrow() {
    for (setup, name, param, resolves) in [
        ("#[derive(Clone)]", "clone", "&mut self", false),
        ("#[derive(Clone)]", "clone", "&self", true),
        ("#[derive(Clone)]", "to_owned", "&mut self", false),
        ("#[derive(Default)]", "default", "&mut self", true),
        ("", "into", "&self", false),
        ("", "into", "self", true),
        ("", "try_into", "&mut self", false),
        ("use std::borrow::Borrow;", "borrow", "&mut self", false),
    ] {
        let src = format!(
            "{setup} struct A;
            impl A {{ fn {name}({param}) -> u8 {{ 1 }} }}
            fn check(mut x: A) {{ x.{name}(); }}"
        );
        check_method(
            &index(&[(LIB, &src)]),
            LIB,
            &src,
            name,
            &[resolves.then_some((LIB, 2, "A"))],
        );
    }
}

#[test]
fn a_local_import_can_reexport_a_trait_from_outside_the_snapshot() {
    let src = "mod prelude; use crate::prelude::Borrow;
        pub struct A; impl A { pub fn borrow(&mut self) -> u8 { 1 } }
        pub fn check(mut x: A) { let _: &A = x.borrow(); }";
    let idx = index(&[
        (LIB, src),
        ("src/prelude.rs", "pub use std::borrow::Borrow;"),
    ]);
    check_method(&idx, LIB, src, "borrow", &[None]);
}

#[test]
fn unresolved_imports_can_supply_earlier_traits_only_in_their_scope() {
    let root = "mod prelude { pub use std::borrow::Borrow; } mod child;";
    let path = "src/child.rs";
    for import in [
        "crate::prelude::Borrow",
        "super::prelude::Borrow as _",
        "crate::prelude /* source */ ::Borrow",
    ] {
        let src = format!(
            "pub struct A; impl A {{ pub fn borrow(&mut self) -> u8 {{ 1 }} }}
            fn test(mut x: A) {{
                x.borrow();
                {{ x.borrow(); use {import}; x.borrow(); }}
                x.borrow();
            }}"
        );
        let yes = Some((path, 1, "A"));
        check_method(
            &index(&[(LIB, root), (path, &src)]),
            path,
            &src,
            "borrow",
            &[yes, None, None, yes],
        );
    }
    let app = "app/src/lib.rs";
    let path = "app/src/caller.rs";
    let lib = "pub mod prelude { pub use support::T; } pub mod caller;";
    for mode in ["&self", "&mut self"] {
        let src = format!(
            "use crate::prelude::T; impl T for A {{}} {} {CHECK}",
            INHERENT.replace("&mut self", mode)
        );
        let mut idx = index(&[(app, lib), (path, &src)]);
        idx.incomplete = true;
        idx.finish_rust_sources(&["support/src/lib.rs"]);
        check(&idx, path, &src, &[None]);
    }
}

#[test]
fn reusing_import_evidence_preserves_receiver_order_and_block_boundaries() {
    let src = "struct A; impl A { fn respond(&self) {} }
        struct B; impl B { fn respond(&mut self) {} }
        fn f(a: A, mut b: B) {
            a.respond(); b.respond();
            { use support::T; a.respond(); b.respond(); a.respond(); }
            b.respond(); a.respond();
        }";
    let path = "app/src/lib.rs";
    let dep = "pub trait T { fn respond(&self) {} } impl<V> T for V {}";
    let a = Some((path, 1, "A"));
    let b = Some((path, 2, "B"));
    let idx = with_support_dependency(src, dep);
    check(&idx, path, src, &[a, b, a, None, a, b, a]);
    let all = idx.links(path).collect::<Vec<_>>();
    for (i, link) in all.iter().enumerate() {
        if link.span.line == 5 {
            let resumed = idx.links_from(path, i).next().unwrap();
            assert_eq!(
                format!("{:?}", resumed.answer),
                format!("{:?}", link.answer)
            );
        }
    }
}

#[test]
fn an_inner_attribute_can_disable_the_whole_method() {
    for (attribute, enabled) in [
        ("#![cfg(any())]", false),
        (
            "#![allow(dead_code)] /* still conditional */ #![cfg_attr(all(), cfg(any()))]",
            false,
        ),
        ("#![cfg(all())]", true),
        ("#![allow(dead_code)]", true),
    ] {
        let src = format!(
            "struct A; impl A {{ fn respond(&self) -> u8 {{ {attribute} 1 }} }}
            struct B; impl B {{ fn respond(&self) -> bool {{ true }} }}
            impl std::ops::Deref for A {{ type Target = B; fn deref(&self) -> &B {{ &B }} }}
            fn check(x: &A) {{ x.respond(); }}"
        );
        check(
            &index(&[(LIB, &src)]),
            LIB,
            &src,
            &[enabled.then_some((LIB, 1, "A"))],
        );
    }
}

#[test]
fn item_macros_can_supply_an_earlier_trait_method() {
    let definition = "macro_rules! define { () => {
        trait T { fn respond(&self) -> bool {true} }
        impl T for A {}
    }; }";
    let src = format!("{INHERENT} {definition} define!(); {CHECK}");
    uncertain(&[(LIB, &src)], LIB, 1);
    let src = format!("{INHERENT} {definition} fn check(mut x: A) {{ x.respond(); define!(); }}");
    uncertain(&[(LIB, &src)], LIB, 1);
    let src = format!(
        "{} macro_rules! make {{ ($t:ident) => {{
            trait T: Sized {{ fn respond(self) -> bool {{ true }} }}
            impl T for $t {{}}
        }}; }}
        fn check(x: A) {{ let _: bool = x.respond(); make!(A); }}
        fn ordinary(x: A) {{ let _: u8 = x.respond(); }}",
        INHERENT.replace("&mut self", "&self"),
    );
    check(
        &index(&[(LIB, &src)]),
        LIB,
        &src,
        &[None, Some((LIB, 1, "A"))],
    );
    let dep = "#[macro_export] macro_rules! make { ($t:ident) => {
        trait T: Sized { fn respond(self) -> bool { true } }
        impl T for $t {}
    }; }";
    let app = format!(
        "{} fn run(x: A) {{ support::make!(A); let _: bool = x.respond(); }}",
        INHERENT.replace("&mut self", "&self")
    );
    uncertain(
        &[("app/src/lib.rs", &app), ("support/src/lib.rs", dep)],
        "app/src/lib.rs",
        1,
    );
}

#[test]
fn a_block_extern_crate_can_hide_an_outer_module() {
    for declaration in [
        "extern crate self as model;",
        "extern crate support as model;",
        "extern crate support as r#model;",
        "extern crate model;",
    ] {
        let lib = format!(
            "mod model;
            fn check() {{
                {{ let x: model::A = get(); x.respond(); {declaration} }}
                let x: model::A = get(); x.respond();
            }}"
        );
        let idx = index(&[(LIB, &lib), ("src/model.rs", MODELS)]);
        check(&idx, LIB, &lib, &[None, Some(("src/model.rs", 2, "A"))]);
    }
    let model = "pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }";
    let support = "pub struct A; impl A { pub fn respond(&self) -> bool { true } }";
    let lib = "mod model;
        fn check() { extern crate support as model; use model::A;
            let x: &A = &A; let _: bool = x.respond(); }";
    check(
        &index(&[
            (LIB, lib),
            ("src/model.rs", model),
            ("support/src/lib.rs", support),
        ]),
        LIB,
        lib,
        &[None],
    );
    let outer = "mod model; use model::A;
        fn check() { extern crate self as model; let x: A = A; let _: u8 = x.respond(); }";
    check(
        &index(&[(LIB, outer), ("src/model.rs", model)]),
        LIB,
        outer,
        &[Some(("src/model.rs", 1, "A"))],
    );
}

#[test]
fn an_item_macro_can_change_a_type_even_before_its_invocation() {
    let src = format!(
        "{MODELS}
        mod model;
        struct Holder {{ item: A }}
        macro_rules! bind {{ () => {{ type A = B; }} }}
        fn check(x: A) {{
            {{ let x: A = B; x.respond(); bind!(); }}
            {{ bind!(); let x: A = B; x.respond(); }}
            {{ choose!(model); let x: model::A = get(); x.respond(); }}
            {{ choose! {{Holder}} let x: Holder = get(); x.item.respond(); }}
            {{ choose!(|| {{}}, A); let x: A = get(); x.respond(); }}
            {{ let x: A = read!(); x.respond(); }}
            x.respond();
        }}"
    );
    let idx = index(&[(LIB, &src), ("src/model.rs", MODELS)]);
    check(&idx, LIB, &src, &[None, None, None, None, None, A, A]);
}

#[test]
fn a_generated_rule_or_alias_can_hide_a_receiver_in_a_descendant() {
    let models = "struct A; impl A { fn respond(&self) -> u8 { 1 } }
                  struct B; impl B { fn respond(&self) -> bool { true } }";
    for generator in [
        "macro_rules! define { () => { macro_rules! replace { () => { const x: B = B; } } } } define!();",
        "macro_rules! define { ($m:ident) => { macro_rules! $m { () => { static x: B = B; } } } } define!{replace}",
        "macro_rules! original { () => { const x: B = B; } }
         pub(crate) use original;
         macro_rules! define { () => { use crate::original as replace; } } define!();",
    ] {
        for body in [
            "replace!(); let _: bool = x.respond();",
            "let _: bool = x.respond(); replace!();",
        ] {
            let caller = format!("{models} fn check(x: &A) {{ {body} }}");
            let local = format!("{generator} {caller}");
            uncertain(&[(LIB, &local)], LIB, 2);
            let child = "src/check.rs";
            let parent = format!("{generator} mod check;");
            uncertain(&[(LIB, &parent), (child, &caller)], child, 2);
        }
    }
    let caller = "src/work/inner/check.rs";
    let parent = "mod inner {
        macro_rules! define { () => { macro_rules! replace { () => { const x: B = B; } } } }
        define!(); mod check;
    }";
    let src = format!("{models} fn run(x: &A) {{ replace!(); x.respond(); }}");
    for file in ["src/work.rs", "src/work/mod.rs"] {
        uncertain(
            &[(LIB, "mod work;"), (file, parent), (caller, &src)],
            caller,
            2,
        );
    }
    let src = format!(
        "{models}
        macro_rules! observe {{ () => {{ () }} }}
        fn run(x: &A) {{ observe!(); x.respond(); }}"
    );
    check(&index(&[(LIB, &src)]), LIB, &src, &[Some((LIB, 1, "A"))]);
}

#[test]
fn a_harmless_local_rule_must_be_in_scope_at_the_invocation() {
    let src = "struct A; impl A { fn respond(&self) {} }
        fn run(x: &A) {
            macro_rules! observe { () => { () } }
            observe!(); x.respond();
            { x.respond(); observe!(); }
        }
        fn other(x: &A) { observe!(); x.respond(); }";
    let root =
        "macro_rules! define { () => { macro_rules! observe { () => { const x: B = B; } } } }
        define!(); mod child;";
    let path = "src/child.rs";
    let child = format!("{src} struct B; impl B {{ fn respond(&self) {{}} }}");
    let a = Some((path, 1, "A"));
    check(
        &index(&[(LIB, root), (path, &child)]),
        path,
        &child,
        &[a, a, None],
    );
}

#[test]
fn a_cached_field_belongs_to_one_declaration_and_one_field_name() {
    let src = "mod a; mod b;
        fn run(x: a::Holder, y: b::Holder) {
            x.item.respond(); y.item.respond(); x.other.respond();
            y.other.respond(); x.item.respond(); y.item.respond();
        }";
    let a = "pub struct Holder { pub item: A, pub other: crate::b::B }
             pub struct A; impl A { pub fn respond(&self) {} }";
    let b = "pub struct Holder { pub item: B, other: crate::a::A }
             pub struct B; impl B { pub fn respond(&self) {} }";
    let idx = index(&[(LIB, src), ("src/a.rs", a), ("src/b.rs", b)]);
    let first = Some(("src/a.rs", 2, "A"));
    let second = Some(("src/b.rs", 2, "B"));
    check(
        &idx,
        LIB,
        src,
        &[first, second, second, None, first, second],
    );
}

#[test]
fn an_item_macro_can_hide_a_parameter_even_with_an_exact_borrow() {
    for item in ["use crate::B as x;", "const x: B = B;", "static x: B = B;"] {
        let src = format!(
            "struct A; impl A {{ fn respond(&self) -> u8 {{ 1 }} }}
             struct B; impl B {{ fn respond(&self) -> bool {{ true }} }}
             macro_rules! bind {{ () => {{ {item} }} }}
             macro_rules! observe {{ () => {{ let _ = (); }} }}
             fn check(x: &A) {{
                 {{ let _: bool = x.respond(); bind!(); }}
                 observe!();
                 let _: u8 = x.respond();
             }}"
        );
        check(
            &index(&[(LIB, &src)]),
            LIB,
            &src,
            &[None, Some((LIB, 1, "A"))],
        );
    }
    let src = "struct A; impl A { fn respond(&self) -> u8 { 1 } }
        struct B; impl B { fn respond(&self) -> bool { true } }
        use support::{prelude::{bind as alias}};
        fn run(x: &A) { let _: bool = x.respond(); alias!(); }";
    let dep = "#[macro_export] macro_rules! bind { () => { use crate::B as x; } }
        pub mod prelude { pub use crate::bind; }";
    uncertain(
        &[("app/src/lib.rs", src), ("support/src/lib.rs", dep)],
        "app/src/lib.rs",
        2,
    );
}

#[test]
fn a_qualified_alias_or_equivalent_macro_name_can_hide_the_receiver() {
    let models = "pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }
        pub struct B; impl B { pub fn respond(&self) -> bool { true } }";
    let rule = "#[macro_export] macro_rules! give { () => { const x: crate::B = crate::B; } }
        pub use crate::give as alias;";
    for (declaration, file, invocation) in [
        (
            "mod helpers;",
            "app/src/helpers.rs",
            "crate::helpers::alias",
        ),
        ("", "support/src/lib.rs", "support::alias"),
    ] {
        let src =
            format!("{models}{declaration} fn test(x: &A) {{ {invocation}!(); x.respond(); }}");
        uncertain(
            &[("app/src/lib.rs", &src), (file, rule)],
            "app/src/lib.rs",
            2,
        );
    }
    for (name, invocation) in [("café", "cafe\u{301}"), ("cafe\u{301}", "café")] {
        let src = format!(
            "{models} fn test(x: &A) {{
            macro_rules! {name} {{ () => {{ const x: B = B; }} }}
            {invocation}!(); x.respond();
        }}"
        );
        uncertain(&[(LIB, &src)], LIB, 2);
    }
}

#[test]
fn an_item_can_come_from_a_nested_macro_or_forwarded_tokens() {
    let src = "struct A; impl A { fn respond(&self) -> u8 { 1 } }
        struct B; impl B { fn respond(&self) -> bool { true } }
        macro_rules! bind { () => { use crate::B as x; } }
        macro_rules! outer { () => { bind!(); } }
        macro_rules! emit { ($($t:tt)*) => { $($t)* } }
        fn check(x: &A) {
            { let _: bool = x.respond(); outer!(); }
            { let _: bool = x.respond(); emit!(use crate::B as x;); }
            { let _: bool = x.respond(); emit!(bind!();); }
            let _: u8 = x.respond();
        }";
    check(
        &index(&[(LIB, src)]),
        LIB,
        src,
        &[None, None, None, Some((LIB, 1, "A"))],
    );
}

#[test]
fn canonically_equivalent_rust_names_can_shadow_values_and_types() {
    let src = format!(
        "{MODELS}
        struct Café;
        impl Café {{ fn respond(&self) {{}} }}
        struct Key;
        impl Key {{ fn respond(&self) {{}} }}
        fn check(café: A) {{
            let cafe\u{301}: B = B;
            café.respond();
            type Cafe\u{301} = B;
            let x: Café = B;
            x.respond();
            type \u{212a}ey = B;
            let k: Key = B;
            k.respond();
            let ordinary: A = A;
            ordinary.respond();
        }}"
    );
    check(&index(&[(LIB, &src)]), LIB, &src, &[None, None, None, A]);
    let plain = format!("{MODELS}fn check(café: A) {{ café.respond(); }}");
    check(&index(&[(LIB, &plain)]), LIB, &plain, &[A]);
}

#[test]
fn a_block_module_can_redirect_a_trait_import() {
    let app = "app/src/lib.rs";
    let support = "pub trait T: Sized { fn respond(self) -> bool { true } } impl<U> T for U {}";
    for (module, items) in [
        (
            "m",
            "mod m { pub extern crate support; } use m::support::T;",
        ),
        (
            "m",
            "use m::support::T; mod m { pub extern crate support; }",
        ),
        (
            "m",
            "mod m { pub extern crate support; } use m::support::{T as _};",
        ),
        (
            "m",
            "mod r#m { pub extern crate support; } use m::support::T;",
        ),
        (
            "K",
            "mod K { pub extern crate support; } use K::support::T;",
        ),
        (
            "K",
            "use K::support::{T as _}; mod r#K { pub extern crate support; }",
        ),
        (
            "Café",
            "mod Cafe\u{301} { pub extern crate support; } use Café::support::T;",
        ),
    ] {
        let src = format!(
            "pub mod {module}; pub struct A; impl A {{ pub fn respond(&self) -> u8 {{ 1 }} }}
             pub fn call(x: A) {{
                 x.respond();
                 {{ {items}
                     x.respond(); }}
                 x.respond();
             }}"
        );
        let mut idx = with_support_dependency(&src, support);
        idx.insert(
            format!("app/src/{module}.rs"),
            parse("pub mod support;"),
            false,
        );
        idx.insert(
            format!("app/src/{module}/support.rs"),
            parse("pub struct T;"),
            false,
        );
        for gap in [false, true] {
            idx.incomplete = gap;
            if gap {
                idx.finish_rust_sources(&["other/src/gap.rs"]);
            }
            let jump = Some((app, 1, "A"));
            check(&idx, app, &src, &[jump, None, jump]);
            let Answer::Matches {
                targets,
                truncated: false,
                ..
            } = idx.lookup(app, 5, 24)
            else {
                panic!("{items}")
            };
            assert_eq!(
                targets.iter().map(|t| t.path).collect::<Vec<_>>(),
                [app, "support/src/lib.rs"]
            );
        }
    }
}

#[test]
fn forwarded_source_names_need_a_matching_use_in_a_rule() {
    let path = "app/src/caller.rs";
    let caller = "pub fn check(x: &crate::A) { x.respond(); }";
    let app = "pub mod caller; pub struct A; impl A { pub fn respond(&self) {} }";
    let other = "pub struct A; impl A { pub fn respond(&self) -> bool { true } }";
    for (rule, argument) in [
        (
            r#"($i:ident) => { $i!("../../app/src/caller.rs"); }"#,
            "include",
        ),
        (
            r#"($a:ident) => { #[$a="../../app/src/caller.rs"] pub mod caller; }"#,
            "path",
        ),
        (
            "($i:ident, $($args:tt)*) => { $i $($args)*; }",
            r#"include, !("../../app/src/caller.rs")"#,
        ),
        (
            "($i:ident, $bang:tt, $args:tt) => { $i /* gap */ $bang $args; }",
            r#"r#include, !, ["../../app/src/caller.rs"]"#,
        ),
        (
            "($($i:ident)+, $bang:tt) => { $($i)+ $bang { \"../../app/src/caller.rs\" }; }",
            "include, !",
        ),
        (
            "($i:ident, $($p:literal)*) => { $i $( !($p) )*; }",
            r#"include, "../../app/src/caller.rs""#,
        ),
    ] {
        let rules = format!("macro_rules! attach {{ {rule} }}");
        let lib = format!("#[macro_use] mod rules; {other} attach!({argument});");
        let mut idx = index(&[(path, caller), ("app/src/lib.rs", app)]);
        let jump = Some(("app/src/lib.rs", 1, "A"));
        idx.insert("support/src/rules.rs".into(), parse(&rules), false);
        check(&idx, path, caller, &[jump]);
        idx.insert("support/src/lib.rs".into(), parse(&lib), false);
        check(&idx, path, caller, &[None]);
        let Answer::Matches {
            targets,
            truncated: false,
            ..
        } = idx.lookup(path, 1, 32)
        else {
            panic!()
        };
        assert_eq!(
            targets.iter().map(|t| t.path).collect::<Vec<_>>(),
            ["app/src/lib.rs", "support/src/lib.rs"]
        );
    }
    // Ordinary names in a macro, a callback with a list of types, and a
    // numeric cast coexist in rust-analyzer without loading another file.
    let lib = format!(
        "{other} names!(include, path, /* ! */ \"!\");
        macro_rules! format_args_again {{ ($fmt:literal, $($tail:tt)*) => {{ format!($fmt $($tail)*) }} }}
        macro_rules! types {{ ($cb:ident) => {{ $cb! {{ I8 U8 }} }} }}
        macro_rules! code {{ ($kind:ident) => {{ convert(Kind::$kind as u16) }} }}"
    );
    check(
        &index(&[
            (path, caller),
            ("app/src/lib.rs", app),
            ("support/src/lib.rs", &lib),
        ]),
        path,
        caller,
        &[Some(("app/src/lib.rs", 1, "A"))],
    );
}

#[test]
fn a_path_in_a_different_crate_can_share_the_callers_source() {
    let app = "pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } } pub mod caller;";
    let other = "pub struct A; impl A { pub fn respond(&self) -> bool { true } }";
    let path = "app/src/caller.rs";
    for parent in ["crate", "super"] {
        let caller = format!("pub fn check(x: {parent}::A) {{ x.respond(); }}");
        for declaration in [
            r#"#[path = "../../app/src/caller.rs"] mod caller;"#,
            r#"#[path /* relative */ = "../../app/src/caller.rs"] mod caller;"#,
            r##"#[r#path = r#"../../app/./src/caller.rs"#] mod caller;"##,
            r#"#[cfg_attr(unix, path = "../../app/src/caller.rs")] mod caller;"#,
            r#"#[path = "\x2e./../app/src/caller.rs"] mod caller;"#,
            r#"#[path = "../../app/src"] mod inner { mod caller; }"#,
            r#"#[path = "../../app"] mod child { mod src { mod caller; } }"#,
            r#"mod inner { #[path = "../../../app/src/caller.rs"] mod caller; }"#,
            r#"#[path = "../../app"] mod child { #[path = "src/caller.rs"] mod caller; }"#,
            r#"#[path = "../../vendor/code"] mod child { #[path = "../../app/src/caller.rs"] mod caller; }"#,
            r#"#[path = "../.."] mod child { #[path = "app/src/caller.rs"] mod caller; }"#,
            r#"mod caller { include!("../../app/src/caller.rs"); }"#,
            r#"include!("../../app/src/caller.rs");"#,
            r#"use std::include as attach; attach!("../../app/src/caller.rs");"#,
            r#"mod helpers { pub use std::include as attach; } helpers::attach!("../../app/src/caller.rs");"#,
            r#"macro_rules! alias { () => { use std::include as attach; } } alias!(); attach!("../../app/src/caller.rs");"#,
            r#"macro_rules! attach { () => { #[path="../../app/src/caller.rs"] mod caller; } } attach!();"#,
            r#"macro_rules! files { ($($p:literal),*) => { $(include!($p);)* } } files!("../../app/src/caller.rs");"#,
            r#"macro_rules! attach { ($i:ident) => { $i!("../../app/src/caller.rs"); } } attach!(include);"#,
            r#"macro_rules! attach { ($a:ident) => { #[$a="../../app/src/caller.rs"] pub mod caller; } } attach!(path);"#,
            r#"macro_rules! attach { ($($i:ident),*) => { $($i!("../../app/src/caller.rs");)* } } attach!(r#include);"#,
            r#"macro_rules! attach { ($a:ident, $p:literal) => { #[cfg_attr(all(), $a=$p)] mod caller; } } attach!(path, "../../app/src/caller.rs");"#,
            r#"macro_rules! attach { ($i:ident) => { use std::$i as read; read!("../../app/src/caller.rs"); } } attach!(include);"#,
            r#"macro_rules! attach { ($a:meta) => { #[$a] mod caller; } } attach!(path="../../app/src/caller.rs");"#,
            r#"macro_rules! attach { ($($i:tt)*) => { $($i)*!("../../app/src/caller.rs"); } } attach!(include);"#,
            r#"macro_rules! attach { ($($a:tt)*) => { #[$($a)* = "../../app/src/caller.rs"] mod caller; } } attach!(path);"#,
            r#"macro_rules! attach { ($i:ident, $($args:tt)*) => { $i $($args)*; } } attach!(include, !("../../app/src/caller.rs"));"#,
            r#"macro_rules! attach { ($($args:tt)+) => { include $($args)+; } } attach!(!("../../app/src/caller.rs"));"#,
            r#"macro_rules! attach { ($bang:tt, $i:ident) => { $i $bang ("../../app/src/caller.rs"); } } attach!(!, include);"#,
        ] {
            let lib = format!("{other} {declaration}");
            uncertain(
                &[
                    ("app/src/lib.rs", app),
                    (path, &caller),
                    ("support/src/lib.rs", &lib),
                ],
                path,
                2,
            );
        }
        let lib = format!(
            "{other} #[path = \"own/caller.rs\"] pub mod caller;
            fn log(path: &str) {{ let _ = format![\"{{path}}\", path = path]; }}"
        );
        let idx = index(&[
            ("support/src/lib.rs", &lib),
            (path, &caller),
            ("app/src/lib.rs", app),
        ]);
        check(&idx, path, &caller, &[Some(("app/src/lib.rs", 1, "A"))]);
    }
}

#[test]
fn variants_do_not_hide_types_or_defeat_local_shadowing() {
    let src = "enum Before { Item(u8), r#model }
mod model;
struct Item;
impl Item { fn respond(&self) {} }
enum After { r#Item, model }
struct Holder { item: Item }
fn direct(h: Holder) { h.item.respond(); }
fn qualified(x: model::Item) { x.respond(); }
fn shadow() { type r#Item = model::Item; let x: Item = get(); x.respond(); }
fn nested() { mod r#model { pub struct Item; } let x: model::Item = get(); x.respond(); }";
    let idx = index(&[
        ("lib.rs", src),
        (
            "model.rs",
            "pub struct Item; impl Item { pub fn respond(&self) {} }",
        ),
    ]);
    check(
        &idx,
        "lib.rs",
        src,
        &[
            Some(("lib.rs", 4, "Item")),
            Some(("model.rs", 1, "Item")),
            None,
            None,
        ],
    );
}

#[test]
fn enclosing_type_shadows_survive_intervening_disjoint_scopes() {
    let src = "struct Item; impl Item { fn respond(&self) {} }
        struct Other; impl Other { fn respond(&self) {} }
        fn shadow() {
            type Item = Other;
            { struct Item; }
            let x: Item = Other; x.respond();
        }
        fn direct() { let x: Item = Item; x.respond(); }";
    check(
        &index(&[("lib.rs", src)]),
        "lib.rs",
        src,
        &[None, Some(("lib.rs", 1, "Item"))],
    );
}

#[test]
fn missing_repository_roots_can_own_nested_sources() {
    let caller = "demo/src/caller.rs";
    let src = "pub fn check(x: crate::A) { x.respond(); }";
    let lib = "demo/src/lib.rs";
    for missing in ["lib.rs", "main.rs", "other.rs"] {
        let mut idx = index(&[
            (
                lib,
                "mod caller; pub struct A; impl A { pub fn respond(&self) {} }",
            ),
            (caller, src),
        ]);
        idx.incomplete = true;
        idx.finish_rust_sources(&[missing]);
        check(
            &idx,
            caller,
            src,
            &[(missing == "other.rs").then_some((lib, 1, "A"))],
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Calls {
    Repeated,
    BlockImport,
    Field,
    DistinctFields,
    VariantNames,
    NestedTypes,
    Distinct,
}

fn repeated_typed_calls(
    trials: usize,
    names: u32,
    imports: Option<u32>,
    calls: Calls,
) -> Vec<Duration> {
    let name = |owner: u32, i: u32| {
        if calls == Calls::Distinct {
            format!("emit_{owner}_{i}")
        } else if names == 1 {
            "emit".to_owned()
        } else {
            format!("emit_{}", i % names)
        }
    };
    let mut sinks = String::new();
    let shared_type = matches!(calls, Calls::VariantNames | Calls::NestedTypes);
    let distinct_fields = shared_type || calls == Calls::DistinctFields;
    for i in 0..if shared_type { 1 } else { 64 } {
        sinks.push_str(&format!("pub struct Sink{i}(pub u32);\nimpl Sink{i} {{\n"));
        for j in 0..names {
            sinks.push_str(&format!(
                "    pub fn {}(&mut self, value: u32) {{\n        self.0 += value;\n    }}\n",
                name(i, j)
            ));
        }
        sinks.push_str("}\n\n");
    }
    let local = calls == Calls::BlockImport;
    if local {
        sinks.push_str("pub struct Event; impl Event { pub const OPEN: u32 = 0; }\n");
    }
    let (module, ty, field) = if calls == Calls::Field || distinct_fields {
        for i in 0..8192 {
            sinks.push_str(&format!(
                "pub struct Holder{i} {{ pub item: Sink{} }}\n",
                if shared_type { 0 } else { i % 64 }
            ));
            if calls == Calls::NestedTypes {
                sinks.push_str(&format!(
                    "pub mod row{i} {{ pub struct Sink0(pub super::Sink0); }}\n"
                ));
            } else if calls == Calls::VariantNames {
                sinks.push_str(&format!("pub enum Row{i} {{ Sink0(Sink0), Empty }}\n"));
            }
        }
        ("pub mod sinks;", "Holder", "item.")
    } else {
        ("mod sinks;", "Sink", "")
    };
    let mut src = format!("{module}\n");
    if let Some(n) = imports {
        let group = (0..n)
            .map(|i| format!("{ty}{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        src.push_str(&format!("use crate::sinks::{{{group}}};"));
    }
    src.push('\n');
    for k in 0..98 {
        if distinct_fields {
            let args = (0..48)
                .map(|j| format!("mut s{j}: sinks::Holder{}", k * 48 + j))
                .collect::<Vec<_>>()
                .join(", ");
            src.push_str(&format!("pub fn submit_{k}({args}) {{\n"));
            for j in 0..48 {
                src.push_str(&format!("    s{j}.item.emit_{j}({});\n", k * 10000 + j));
            }
            src.push_str("}\n\n");
            continue;
        }
        let arg = if imports.is_some() {
            "mut sink: "
        } else {
            "sink: &mut "
        };
        let prefix = if k % 64 < imports.unwrap_or(0) {
            ""
        } else {
            "sinks::"
        };
        src.push_str(&format!(
            "pub fn submit_{k}({arg}{prefix}{ty}{}) {{\n",
            k % 64
        ));
        if local {
            src.push_str("    use crate::sinks::Event;\n");
        }
        for i in 0..48 {
            let value = if local && i == 0 {
                "Event::OPEN".into()
            } else {
                (10000 * k + i).to_string()
            };
            src.push_str(&format!("    sink.{field}{}({value});\n", name(k % 64, i)));
        }
        src.push_str(if local { "}\n" } else { "}\n\n" });
    }
    assert_eq!(src.lines().count(), 5000);
    let idx = index(&[("lib.rs", &src), ("sinks.rs", &sinks)]);
    let mut times = vec![];
    for _ in 0..trials {
        let start = Instant::now();
        let links = std::hint::black_box(idx.links("lib.rs").collect::<Vec<_>>());
        times.push(start.elapsed());
        assert_eq!(
            links.len(),
            if distinct_fields {
                4704 + 3 * (4704 - 98)
            } else if local {
                98 * 4
            } else if calls == Calls::Field {
                4704
            } else {
                0
            } + match imports {
                Some(16) => 9786,
                Some(64) => 9768,
                _ => 9801,
            }
        );
        let mut methods = 0;
        for link in links {
            if let Answer::Jump { target, .. } = link.answer
                && target.kind == Some(Kind::Method)
            {
                assert_eq!(target.path, "sinks.rs");
                let owner = if shared_type {
                    0
                } else if distinct_fields {
                    methods % 64
                } else {
                    methods / 48 % 64
                };
                let method = methods % names;
                assert_eq!(target.span.line, 3 + owner * (4 + names * 3) + method * 3);
                methods += 1;
            }
        }
        assert_eq!(methods, 4704);
    }
    times
}

#[test]
fn repeated_calls_across_64_owners_keep_their_targets() {
    for names in [1, 48] {
        repeated_typed_calls(1, names, None, Calls::Repeated);
        repeated_typed_calls(1, names, Some(64), Calls::Repeated);
    }
    for calls in [Calls::BlockImport, Calls::Distinct] {
        repeated_typed_calls(1, 48, Some(64), calls);
    }
}

#[test]
#[ignore = "run alone in release mode to measure the 5,000-line resolution budget"]
fn repeated_typed_calls_resolve_within_the_file_budget() {
    for (names, calls) in [
        (1, Calls::Repeated),
        (48, Calls::Repeated),
        (48, Calls::BlockImport),
        (48, Calls::Distinct),
        (48, Calls::Field),
    ] {
        for imports in [None, Some(16), Some(64)] {
            eprint!("{calls:?}, {names} names, {imports:?} imports: ");
            check_budget(repeated_typed_calls(21, names, imports, calls));
        }
    }
}

#[test]
fn statement_macros_affect_only_their_enclosing_blocks() {
    let src = "struct A; impl A { fn respond(&self) {} }
        struct B; impl B { fn respond(&self) {} }
        macro_rules! observe { () => { let _ = (); } }
        macro_rules! bind { () => { const x: B = B; } }
        fn check(x: &A) {
            observe!(); x.respond();
            { x.respond(); { x.respond(); observe!(); } bind!(); }
            { observe!(); x.respond(); }
            { bind!(); x.respond(); }
            x.respond();
        }";
    let a = Some((LIB, 1, "A"));
    check(
        &index(&[(LIB, src)]),
        LIB,
        src,
        &[a, None, None, a, None, a],
    );
}

#[test]
#[ignore = "run alone in release mode to measure the 5,000-line resolution budget"]
fn statement_macro_resolution_budget() {
    let mut src = "pub struct A; impl A { pub fn respond(&self) {} }\nmacro_rules! observe { ($x:expr) => { let _ = $x; } }\n".to_owned();
    for i in 0..5 {
        src.push_str(&format!("pub fn check_{i}(x: &A) {{\n"));
        for j in 0..250 {
            src.push_str(&format!("    observe!({j});\n"));
        }
        src.push_str(&"    x.respond();\n".repeat(746));
        src.push_str("}\n\n");
    }
    src.push_str("\n\n\n");
    assert_eq!(src.lines().count(), 5000);
    let idx = index(&[("lib.rs", &src)]);
    let mut times = vec![];
    for _ in 0..21 {
        let start = Instant::now();
        let links = std::hint::black_box(idx.links("lib.rs").collect::<Vec<_>>());
        times.push(start.elapsed());
        assert_eq!(links.len(), 8730);
        let mut methods = 0;
        for link in links {
            if let Answer::Jump { target, .. } = link.answer
                && target.kind == Some(Kind::Method)
            {
                assert_eq!((target.path, target.span.line), ("lib.rs", 1));
                methods += 1;
            }
        }
        assert_eq!(methods, 3730);
    }
    check_budget(times);
}

#[test]
#[ignore = "run alone in release mode to measure the 5,000-line resolution budget"]
fn distinct_field_owners_resolution_budget() {
    check_budget(repeated_typed_calls(21, 48, None, Calls::DistinctFields));
}

#[test]
#[ignore = "run alone in release mode to measure the 5,000-line resolution budget"]
fn field_type_sharing_a_name_with_enum_variants_resolution_budget() {
    check_budget(repeated_typed_calls(21, 48, None, Calls::VariantNames));
}

#[test]
#[ignore = "run alone in release mode to measure the 5,000-line resolution budget"]
fn field_type_repeated_in_disjoint_modules_resolution_budget() {
    check_budget(repeated_typed_calls(21, 48, None, Calls::NestedTypes));
}

#[test]
fn repeated_bindings_keep_the_previous_value_during_initialization() {
    let mut src = format!("{MODELS}fn send() {{\nlet item: A = A;\n");
    let mut expected = vec![];
    for _ in 0..24 {
        src.push_str("let mut item: B = { item.respond(); B };\n");
        src.push_str("let item: A = { item.respond(); A };\n");
        expected.extend([A, B]);
    }
    src.push_str("{ let item = opaque(); item.respond(); }\nitem.respond();\n}");
    expected.extend([None, A]);
    check(&index(&[(LIB, &src)]), LIB, &src, &expected);
}

#[test]
#[ignore = "run alone in release mode to measure the 5,000-line resolution budget"]
fn successive_bindings_resolution_budget() {
    for (before, inside, after) in [
        ("", "", ""),
        ("pub struct Job { pub state: Holder }\n", "", ""),
        ("", "", "pub fn other(state: Holder) { drop(state); }\n"),
        ("", "    fn state() {}\n    state();\n", ""),
    ] {
        let padding = 14 - before.lines().count() - inside.lines().count() - after.lines().count();
        let mut src = format!(
            "{before}{}",
            "// Generated dispatch table.\n".repeat(padding)
        );
        src.push_str("pub struct Sink;\nimpl Sink {\n    pub fn respond(&self, _value: u32) {}\n}\npub struct Holder {\n    pub item: Sink,\n}\npub fn send(create: impl Fn(u32) -> Holder) {\n");
        src.push_str(inside);
        for i in 0..553 {
            src.push_str(&format!("    let state: Holder = create({i});\n"));
            for value in 0..8 {
                src.push_str(&format!("    state.item.respond({value});\n"));
            }
        }
        src.push_str("}\n");
        src.push_str(after);
        let method = 17 - (inside.lines().count() + after.lines().count()) as u32;
        assert_eq!(src.lines().count(), 5000);
        let idx = index(&[(LIB, &src)]);
        let mut times = vec![];
        for _ in 0..21 {
            let start = Instant::now();
            let links = std::hint::black_box(idx.links(LIB).collect::<Vec<_>>());
            times.push(start.elapsed());
            let mut methods = 0;
            for link in links {
                if let Answer::Jump { target, .. } = link.answer
                    && target.kind == Some(Kind::Method)
                {
                    assert_eq!((target.container, target.span.line), (Some("Sink"), method));
                    assert_eq!(
                        link.span.line,
                        method + 7 + inside.lines().count() as u32 + methods + methods / 8
                    );
                    methods += 1;
                }
            }
            assert_eq!(methods, 4424);
        }
        check_budget(times);
    }
}

#[test]
fn repeated_parameter_names_still_respect_nested_bindings() {
    let mut src = MODELS.to_owned();
    let mut expected = vec![];
    for i in 0..32 {
        src.push_str(&format!(
            "fn check_{i}(x: &A, y: &mut B) {{ x.respond(); y.respond(); }}\n"
        ));
        expected.extend([A, B]);
    }
    src.push_str("fn nested(x: &A) {");
    src.push_str(&"{ let x: &mut B = &mut B; x.respond(); }".repeat(8));
    expected.extend([B; 8]);
    src.push_str("x.respond(); }");
    expected.push(A);
    check(&index(&[(LIB, &src)]), LIB, &src, &expected);
}

#[test]
#[ignore = "run alone in release mode to measure the 5,000-line resolution budget"]
fn many_small_methods_resolution_budget() {
    let mut src = String::from(
        "pub struct Sink;\nimpl Sink { pub fn respond(&self) {} }\npub struct Holder { pub item: Sink }\nimpl Holder {\n",
    );
    for i in 0..1568 {
        src.push_str(&format!("    pub fn send_{i}(&self) {{ self.item.respond();\n        self.item.respond();\n        self.item.respond(); }}\n"));
    }
    // An overlapping pair of self scopes must not force a scan of every method.
    src.push_str("    pub fn nested(&self) { struct Inner; impl Inner { fn get(&self) {} } Inner.get(); }\n}\n");
    src.push_str(&"\n".repeat(290));
    assert_eq!(src.lines().count(), 5000);
    let idx = index(&[("lib.rs", &src)]);
    let mut times = vec![];
    for _ in 0..21 {
        let start = Instant::now();
        let links = std::hint::black_box(idx.links("lib.rs").collect::<Vec<_>>());
        times.push(start.elapsed());
        let mut methods = 0;
        for link in links {
            if let Answer::Jump { target, .. } = link.answer
                && target.kind == Some(Kind::Method)
            {
                assert_eq!((target.container, target.span.line), (Some("Sink"), 2));
                methods += 1;
            }
        }
        assert_eq!(methods, 4704);
    }
    check_budget(times);
}

fn check_budget(mut times: Vec<Duration>) {
    times.sort_unstable();
    eprintln!("median {:?}, p95 {:?}", times[10], times[19]);
    assert!(times[19] < Duration::from_millis(20), "{times:?}");
}

#[test]
fn qualified_type_ranking_survives_the_match_limit() {
    for count in [1, 64] {
        let mut src = String::new();
        for i in 0..count {
            src.push_str(&format!(
                "struct B{i}; impl B{i} {{ fn respond(&self) {{}} }}\n"
            ));
        }
        src.push_str("struct A; impl A { fn respond(&self) {} }\n");
        for (i, ty) in [
            "crate:: A",
            "crate::\n    A",
            "crate:: /* type */ A",
            "crate:: // type\n    A",
            "crate :: A",
        ]
        .iter()
        .enumerate()
        {
            src.push_str(&format!("fn send{i}(x: &{ty}) {{\n    x.respond();\n}}\n"));
        }
        let idx = index(&[("lib.rs", &src)]);
        check(&idx, "lib.rs", &src, &[None; 5]);
        for (i, line) in src.lines().enumerate() {
            if line.contains("x.respond") {
                let Answer::Matches {
                    targets, truncated, ..
                } = idx.lookup("lib.rs", i as u32 + 1, 7)
                else {
                    panic!()
                };
                assert_eq!(truncated, count == 64);
                let mut expected = vec!["A".to_owned()];
                expected.extend((0..count.min(63)).map(|j| format!("B{j}")));
                assert_eq!(
                    targets
                        .iter()
                        .map(|t| t.container.unwrap())
                        .collect::<Vec<_>>(),
                    expected
                );
            }
        }
    }
}

#[test]
fn mixed_bindings_preserve_declarations_initializers_and_pattern_ties() {
    let mut src = format!("{MODELS}struct Job {{ x: A }}\nfn send(x: &A) {{\n");
    let mut expected = vec![];
    for _ in 0..20 {
        src.push_str("let mut x: B = { x.respond(); B };\n");
        src.push_str("{ let x: A = { x.respond(); A }; x.respond(); }\n");
        src.push_str("let x: A = { x.respond(); A };\n");
        expected.extend([A, B, A, B]);
    }
    src.push_str("if let Some(x) = Some(B) { x.respond(); } else { x.respond(); }\n");
    src.push_str("match Ok::<A,A>(A) { Ok(x) | Err(x) => x.respond() };\n");
    src.push_str("let Some(x) = Some(B) else { x.respond(); return };\nx.respond();\n}\n");
    src.push_str("fn other(x: A) { x.respond(); }");
    expected.extend([None, A, None, A, None, A]);
    let idx = index(&[(LIB, &src)]);
    check(&idx, LIB, &src, &expected);
    for i in 0..20 {
        let row = 8 + 3 * i;
        for (line, col, dest) in [
            (row, 9, row),
            (row, 18, if i == 0 { 7 } else { row - 1 }),
            (row + 1, 16, row),
            (row + 1, 34, row + 1),
            (row + 2, 14, row),
        ] {
            let answer = idx.lookup(LIB, line, col);
            assert!(
                matches!(&answer, Answer::Jump { target, .. } if target.span.line == dest),
                "{line}:{col} {answer:?}"
            );
        }
    }
    let answer = idx.lookup(LIB, 69, 40);
    assert!(
        matches!(&answer, Answer::Matches { targets, .. } if targets.len() == 2 && targets.iter().all(|t| t.span.line == 69)),
        "{answer:?}"
    );
}

#[test]
fn raw_bindings_still_hide_typed_receivers() {
    let src = format!(
        "{MODELS}fn send(x: A) {{ {} x.respond(); }}",
        "{ let r#x = B; x.respond(); }".repeat(20)
    );
    let mut expected = vec![None; 20];
    expected.push(A);
    check(&index(&[(LIB, &src)]), LIB, &src, &expected);
}

#[test]
fn local_items_keep_the_earlier_bare_matches_in_order() {
    for first in [true, false] {
        let item = "fn x() {}\n";
        let mut src = format!("{MODELS}fn send() {{\n");
        if first {
            src.push_str(item);
        }
        src.push_str(&"let x: A = A;\n".repeat(80));
        if !first {
            src.push_str(item);
        }
        src.push_str("x.respond();\n}");
        let idx = index(&[(LIB, &src)]);
        check(&idx, LIB, &src, &[A]);
        let links = idx.links(LIB).collect::<Vec<_>>();
        for row in [22, 70, 71, 88] {
            let col = if row == 88 { 1 } else { 5 };
            let link = links
                .iter()
                .find(|l| l.span.line == row && l.span.columns[0] == col)
                .unwrap();
            for answer in [&link.answer, &idx.lookup(LIB, row, col)] {
                let Answer::Matches {
                    targets, truncated, ..
                } = answer
                else {
                    panic!("{answer:?}")
                };
                let mut lines = (7..=row.min(87)).collect::<Vec<_>>();
                if !first && row < 87 {
                    lines.push(87);
                }
                assert_eq!(*truncated, lines.len() > 64);
                lines.truncate(64);
                assert_eq!(
                    targets.iter().map(|t| t.span.line).collect::<Vec<_>>(),
                    lines
                );
            }
        }
    }
}
