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
    let lib = "mod a; mod b;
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
    let src = "mod a; mod b;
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
