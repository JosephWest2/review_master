//! A declared Java method is ready with the file. A spelling match still
//! needs an explicit lookup, even when it has only one candidate.
use rvw_intelligence::{
    Grammar,
    navigation::{Answer, Badge, Index, Kind, SkippedJava},
};
use std::time::{Duration, Instant};

const CALLER: &str = "app/Use.java";

fn insert(index: &mut Index, path: &str, source: &str) {
    let symbols = Grammar::Java
        .symbols(source, Instant::now() + Duration::from_secs(2))
        .unwrap();
    index.insert(path.to_owned(), symbols.into(), false);
}

fn index(source: &str, others: &[(&str, &str)]) -> Index {
    let mut index = Index::default();
    insert(&mut index, CALLER, source);
    for &(path, src) in others {
        insert(&mut index, path, src);
    }
    index
}

fn answers<'a>(index: &'a Index, source: &str, site: &str) -> [Answer<'a>; 2] {
    let start = source.find(site).unwrap() + site.rfind('.').map_or(0, |dot| dot + 1);
    let prefix = &source[..start];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32 + 1;
    let column = prefix.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
    let link = index
        .links(CALLER)
        .find(|l| l.span.line == line && l.span.columns[0] == column)
        .unwrap_or_else(|| panic!("missing link for {site}"));
    [link.answer, index.lookup(CALLER, line, column)]
}

fn jump(index: &Index, source: &str, site: &str, path: &str, line: u32) {
    for answer in answers(index, source, site) {
        let Answer::Jump { badge, target } = &answer else {
            panic!("{site}: {answer:?}");
        };
        assert_eq!(
            *badge,
            if path == CALLER {
                Badge::Scoped
            } else {
                Badge::Resolved
            }
        );
        assert_eq!(
            (target.path, target.span.line),
            (path, line),
            "{site}: {answer:?}"
        );
        assert_eq!(target.kind, Some(Kind::Method));
        assert!(target.signature.is_some());
    }
}

fn list(index: &Index, source: &str, site: &str) {
    let [link, lookup] = answers(index, source, site);
    assert!(matches!(link, Answer::NameOnly), "{site}: {link:?}");
    assert!(
        matches!(
            lookup,
            Answer::Matches {
                badge: Badge::BestMatches,
                ref targets,
                ..
            } if !targets.is_empty()
        ),
        "{site}: {lookup:?}"
    );
}

#[test]
fn parameters_locals_and_construction_use_the_declared_contract() {
    let source = "package app;
class Printer<T> {
    /** Print a label. */
    void print(T label) {}
}
interface Output { void write(); }
class Device implements Output { public void write() {} }
class Use {
    void run(final Printer<String> printer, Output sink) {
        Printer<String> p = new Printer<>(), other = p;
        p.print(\"p\");
        other.print(\"other\");
        printer.print(\"param\");
        var local = new Printer<String>();
        local.print(\"local\");
        new Printer<String>().print(\"new\");
        Output first = new Device();
        first.write();
        sink = new Device();
        sink.write();
        Output assigned;
        assigned = first;
        assigned.write();
    }
}";
    let index = index(source, &[]);
    for site in [
        "p.print",
        "other.print",
        "printer.print",
        "local.print",
        "new Printer<String>().print",
    ] {
        jump(&index, source, site, CALLER, 4);
        let [Answer::Jump { target, .. }, _] = answers(&index, source, site) else {
            unreachable!()
        };
        assert_eq!(target.container, Some("Printer"));
        assert_eq!(target.signature, Some("void print(T label) {}"));
        assert_eq!(target.documentation, Some("Print a label."));
    }
    for site in ["first.write", "sink.write", "assigned.write"] {
        jump(&index, source, site, CALLER, 6);
    }
}

const TYPES: &[(&str, &str)] = &[
    (
        "api/View.java",
        "package api;\npublic interface View {\n/** Render the response. */\nvoid render();\n}",
    ),
    (
        "app/View.java",
        "package app;\npublic class View { public void render() {} }",
    ),
    (
        "other/View.java",
        "package other; public interface View { void render(); }",
    ),
];

#[test]
fn same_file_package_single_import_and_qualified_names_are_distinct() {
    let source = "package app; import api.View; import other.*;
class Use {
    void run(View view, app.View local, other.View qualified) {
        view.render();
        local.render();
        qualified.render();
    }
}
class Implementation implements View { public void render() {} }";
    let imported = index(source, TYPES);
    jump(&imported, source, "view.render", "api/View.java", 4);
    list(&imported, source, "local.render");
    list(&imported, source, "qualified.render");
    let clear = source.replace(" import other.*;", "");
    let qualified = index(&clear, TYPES);
    jump(&qualified, &clear, "local.render", "app/View.java", 2);
    jump(&qualified, &clear, "qualified.render", "other/View.java", 1);
    let source =
        "package app; import other.*; class Use { void run(View view) { view.render(); } }";
    let mut sibling = index(source, TYPES);
    jump(&sibling, source, "view.render", "app/View.java", 2);
    sibling.incomplete = true;
    list(&sibling, source, "view.render");
    sibling.incomplete = false;
    insert(
        &mut sibling,
        "copy/View.java",
        "package app; public class View {}",
    );
    list(&sibling, source, "view.render");
}

#[test]
fn ambiguous_or_missing_types_cannot_borrow_a_method_from_a_namesake() {
    for imports in [
        "import missing.View;",
        "import missing.View; import api.View;",
        "import api.View; import other.View;",
        "import static missing.Owner.View;",
    ] {
        let source =
            format!("package app; {imports} class Use {{ void run(View v) {{ v.render(); }} }}");
        list(&index(&source, TYPES), &source, "v.render");
    }
    let source = "package test; import api.*; import other.*; class Use { void run(View v) { v.render(); } }";
    list(&index(source, TYPES), source, "v.render");
    let source = "package app; class Use { void run(missing.View v) { v.render(); } }";
    list(&index(source, TYPES), source, "v.render");
}

#[test]
fn binding_and_type_scope_are_checked_at_their_own_sites() {
    let source = "package app; import api.View;
class Use {
    View value;
    void run() {
        { other.View value = make(); value.render(); }
        try (View resource = create()) { resource.render(); }
        for (View candidate : all()) candidate.render();
        runWith((View typed) -> typed.render());
    }
    void call(View param) {
        class View { void render() {} }
        param.render();
    }
    <View> void generic(View unknown) { unknown.render(); }
    void test(other.View $v, View v) { $v.render(); v.render(); }
}";
    let index = index(source, TYPES);
    jump(&index, source, "value.render", "other/View.java", 1);
    for site in [
        "resource.render",
        "candidate.render",
        "typed.render",
        "param.render",
        " v.render",
    ] {
        jump(&index, source, site, "api/View.java", 4);
    }
    jump(&index, source, "$v.render", "other/View.java", 1);
    list(&index, source, "unknown.render");
}

#[test]
fn method_owner_comes_from_the_declaring_body() {
    let source = "package app;
class A {
    static class View { void render() {} }
    void show(View a) { a.render(); }
}
class B {
    static class View { void render() {} }
    void show(View b) { b.render(); }
}
class Empty {
    Runnable r = new Runnable() { public void render() {} };
}
class Use { void run(Empty empty) { empty.render(); } }";
    let index = index(source, TYPES);
    jump(&index, source, "a.render", CALLER, 3);
    jump(&index, source, "b.render", CALLER, 7);
    list(&index, source, "empty.render");
}

#[test]
fn preserve_overloads_static_calls_and_unsupported_receivers() {
    let source = "package app;
class Service {
    void load() {}
    void load(int n) {}
    static void start() {}
    void stop() {}
    static void stop(String s) {}
    void read(int n) {}
    private void close() {}
    void send() {}
}
class Use {
    void run(Service s, Service[] array, Service suffix[], Object object) {
        s.load(3); s.start(); s.stop(); s.read(); s.close();
        Service.start(); array.send(); suffix.send(); object.send();
        var result = makeService(); result.send();
        var anonymous = new Service() { void send() {} }; anonymous.send();
        missing.send(); get().send();
    }
}";
    let index = index(source, &[]);
    for site in [
        "s.load",
        "s.start",
        "s.stop",
        "s.read",
        "s.close",
        "Service.start",
        "array.send",
        "suffix.send",
        "object.send",
        "result.send",
        "anonymous.send",
        "missing.send",
        "get().send",
    ] {
        list(&index, source, site);
    }
    let [_, Answer::Matches { targets, .. }] = answers(&index, source, "s.load") else {
        unreachable!()
    };
    assert_eq!(targets.len(), 2);
    let [_, Answer::Matches { targets, .. }] = answers(&index, source, "s.start") else {
        unreachable!()
    };
    assert_eq!(targets.len(), 1);
}

#[test]
fn inherited_overloads_and_non_declaring_owners_are_uncertain() {
    let source = "package app;
class Base { void save(int n) {} void run() {} }
class Child extends Base { void save(String s) {} }
class Use { void show(Child c) { c.save(1); c.run(); } }";
    let index = index(source, &[]);
    list(&index, source, "c.save");
    list(&index, source, "c.run");
}

#[test]
fn shadowing_recovers_the_field_and_keeps_inferred_bindings_uncertain() {
    let source = "package app; import api.View;
class Use {
    View current;
    void show(other.View current) {
        current.render();
        this.current.render();
    }
    void use(Object raw) {
        with(current -> current.render(/* lambda */));
        if (raw instanceof Other current) current.render(/* pattern */);
        { var current = make(); current.render(/* inferred */); }
        current.render(/* field */);
    }
}";
    let index = index(source, TYPES);
    jump(&index, source, "current.render()", "other/View.java", 1);
    jump(&index, source, "this.current.render()", "api/View.java", 4);
    jump(
        &index,
        source,
        "current.render(/* field",
        "api/View.java",
        4,
    );
    for site in [
        "current.render(/* lambda",
        "current.render(/* pattern",
        "current.render(/* inferred",
    ] {
        list(&index, source, site);
    }
}

#[test]
fn an_inherited_member_type_can_shadow_a_top_level_type() {
    let source = "package app; import api.View;
class Base { static class View { public void render() {} } }
class Use extends Base { void run(View view) { view.render(); } }";
    list(&index(source, TYPES), source, "view.render");
}

#[test]
fn type_parameters_and_constructor_assignments_have_lexical_scope() {
    let source = "package app;
class Parent {
    void run() {}
}
class Child extends Parent { void run() {} }
class Use<View> {
    void show(View view) { view.render(); }
    void run() {
        var parent = new Parent();
        parent = new Child();
        parent.run();
        var other = new app.View();
        other.render();
    }
}";
    let index = index(source, TYPES);
    list(&index, source, "view.render");
    jump(&index, source, "parent.run", CALLER, 3);
    jump(&index, source, "other.render", "app/View.java", 2);
}

#[test]
fn never_turn_an_incompatible_declaration_into_a_method_card() {
    let source = "package app;
class Writer {
    Writer() {}
    void open(String first, String... rest) {}
    boolean equals(Writer other) { return false; }
}
class Use { void run(Writer writer) {
    writer.open(\"first\");
    writer.open(\"first\", \"next\", \"last\");
    writer.open();
    writer.equals(42);
    writer.Writer();
} }";
    let index = index(source, &[]);
    jump(&index, source, "writer.open(\"first\")", CALLER, 4);
    jump(&index, source, "writer.open(\"first\",", CALLER, 4);
    list(&index, source, "writer.open()");
    list(&index, source, "writer.equals");
    list(&index, source, "writer.Writer");
}

#[test]
fn repeated_receivers_keep_distinct_scopes_and_ties() {
    let mut source = "package app; class Use {\n".to_owned();
    for i in 0..32 {
        let ty = if i % 2 == 0 { "api.View" } else { "other.View" };
        source.push_str(&format!("void run{i}({ty} view) {{ view.render(); }}\n"));
    }
    source.push_str("void outside() { view.render(); }\n}");
    let repeated = index(&source, TYPES);
    for i in 0..32 {
        let site = format!(
            "run{i}({} view) {{ view.render",
            if i % 2 == 0 { "api.View" } else { "other.View" }
        );
        if i % 2 == 0 {
            jump(&repeated, &source, &site, "api/View.java", 4);
        } else {
            jump(&repeated, &source, &site, "other/View.java", 1);
        }
    }
    list(&repeated, &source, "outside() { view.render");
    let shadowed = source.replace("class Use {", "class Use { api.View view;");
    let fields = index(&shadowed, TYPES);
    jump(
        &fields,
        &shadowed,
        "run3(other.View view) { view.render",
        "other/View.java",
        1,
    );
    jump(
        &fields,
        &shadowed,
        "outside() { view.render",
        "api/View.java",
        4,
    );
    let tied = source.replace("outside()", "outside(View view, other.View view)");
    list(
        &index(&tied, TYPES),
        &tied,
        "outside(View view, other.View view) { view.render",
    );
}

#[test]
fn a_wildcard_needs_a_complete_view_and_a_single_source() {
    let source = "package test; import api.*; class Use { void run(View v) { v.render(); } }";
    let mut single = index(source, TYPES);
    jump(&single, source, "v.render", "api/View.java", 4);
    single.incomplete = true;
    list(&single, source, "v.render");
    for imports in ["import api.*; import missing.*;", "import static api.*;"] {
        let src = source.replace("import api.*;", imports);
        list(&index(&src, TYPES), &src, "v.render");
    }
}

#[test]
fn initializers_handlers_and_varargs_keep_their_own_scopes() {
    let source = "package app; import api.View;
class Use {
    { other.View local = make(); local.render(); }
    void outside() { local.render(); }
    View current;
    void send(other.View... current) { current.render(/* array */); }
    void run() {
        try { work(); }
        catch (other.View current) { current.render(/* handler */); }
        catch (View | Failure current) { current.render(/* union */); }
        current.render(/* field */);
    }
}";
    let index = index(source, TYPES);
    jump(&index, source, "local.render()", "other/View.java", 1);
    list(&index, source, "outside() { local.render");
    jump(
        &index,
        source,
        "current.render(/* handler",
        "other/View.java",
        1,
    );
    jump(
        &index,
        source,
        "current.render(/* field",
        "api/View.java",
        4,
    );
    list(&index, source, "current.render(/* union");
    list(&index, source, "current.render(/* array");
}

#[test]
fn implicit_zero_argument_methods_can_beat_a_varargs_method() {
    let source = "class View { String toString(String... values) { return null; } }
class Use { void run(View view) { view.toString(); } }";
    list(&index(source, &[]), source, "view.toString");
}

#[test]
fn malformed_declarations_do_not_supply_constructor_evidence() {
    let source = "package app;
class Use {
    var field = new View();
    void run() {
        field.render();
        var one = new View(), two = new View();
        two.render();
    }
}";
    let index = index(source, TYPES);
    list(&index, source, "field.render");
    list(&index, source, "two.render");
}

#[test]
fn package_identity_comes_from_the_name_even_with_comments() {
    let source = "package app; import api.View; class Use { void run(View v) { v.render(); } }";
    let api = "package /* public */ api; public interface View { void render(); }";
    jump(
        &index(source, &[("src/View.java", api)]),
        source,
        "v.render",
        "src/View.java",
        1,
    );
    let malformed = source.replace("api.View", "View");
    list(&index(&malformed, TYPES), &malformed, "v.render");
}

#[test]
fn default_package_and_access_restrict_the_owner_and_method() {
    let source = "class Use { void run(View view) { view.render(); } }";
    let view = "class View { void render() {} }";
    let mut unnamed = index(source, &[("other/View.java", view)]);
    list(&unnamed, source, "view.render");
    insert(&mut unnamed, "app/View.java", view);
    jump(&unnamed, source, "view.render", "app/View.java", 1);
    let source =
        "package test; import api.View; class Use { void run(View view) { view.render(); } }";
    for api in [
        "package api; interface View { void render(); }",
        "package api; public class View { void render() {} }",
        "package api; public class View { protected void render() {} }",
        "package api; public interface View { private void render() {} }",
    ] {
        list(
            &index(source, &[("api/View.java", api)]),
            source,
            "view.render",
        );
    }
}

#[test]
fn many_namesakes_keep_the_declaring_scope_and_all_overloads() {
    let mut source = "class Use {\n".to_owned();
    for i in 0..24 {
        source.push_str(&format!(
            "class A{i} {{ class View {{ void render() {{}} }} void show(View view) {{ view.render(); }} }}\n"
        ));
    }
    source.push_str(
        "class B { class View { void render() {} void render(int i) {} }
        void overloaded(View view) { view.render(); } } }",
    );
    let index = index(&source, &[]);
    for i in [0, 10, 23] {
        let prefix = format!(
            "class A{i} {{ class View {{ void render() {{}} }} void show(View view) {{ view.render"
        );
        jump(&index, &source, &prefix, CALLER, i + 2);
    }
    list(&index, &source, "overloaded(View view) { view.render");
}

#[test]
fn anonymous_member_types_end_with_their_own_body() {
    for (container, declaration) in [
        ("class Use", "Object obj = new Object() { BODY };"),
        (
            "class Use",
            "void init() { Object obj = new Object() { BODY }; AFTER }",
        ),
        ("enum Use", "ONE { BODY };"),
    ] {
        let body = "class View { void render() {} }";
        let members = declaration
            .replace("BODY", body)
            .replace("AFTER", "View local = new View(); local.render();");
        let source = format!(
            "class View {{ void render() {{}} }}\n{container} {{ {members}
                void run(View v) {{ v.render(); }}
            }}"
        );
        let index = index(&source, &[]);
        jump(&index, &source, "v.render", CALLER, 1);
        if declaration.contains("AFTER") {
            jump(&index, &source, "local.render", CALLER, 1);
        }
    }
}

#[test]
fn inherited_member_types_shadow_imports_in_each_kind_of_derived_body() {
    for caller in [
        "class Use { Base b = new Base() { BODY }; }",
        "enum Use implements Base { ONE; BODY }",
        "enum Use implements Base { ONE { BODY }; }",
        "record Use(int n) implements Base { BODY }",
        "interface Use extends Base { default BODY }",
        "class Use { Base b = new Base() { class Inner { BODY } }; }",
    ] {
        let source = format!(
            "package app; import api.View;
             interface Base {{ class View {{ public void render() {{}} }} }}
             {}
             class Separate {{ void test(View fresh) {{ fresh.render(); }} }}",
            caller.replace(
                "BODY",
                "void run(View v) { v.render(); new View().render(); }"
            )
        );
        let index = index(&source, TYPES);
        list(&index, &source, "v.render");
        list(&index, &source, "new View().render");
        jump(&index, &source, "fresh.render", "api/View.java", 4);
    }
}

#[test]
fn a_missing_ancestor_may_supply_a_type_even_in_a_complete_index() {
    let source = "class Entry<K,V> { V getValue() { return null; } }
        abstract class Use implements java.util.Map<String, String> {
            void run(Entry<String, String> v) { v.getValue(); }
        }";
    list(&index(source, &[]), source, "v.getValue");
    for caller in [
        "class Use extends lib.Base { BODY }",
        "class Use extends Mid { BODY } class Mid extends lib.Base {}",
        "class Use implements Known, Missing<View> { BODY } interface Known {}",
        "class Use extends Missing { class Inner { BODY } }",
        "class Use { Object o = new Missing() { BODY }; }",
        "class Use { Outer outer; Object o = outer.new Nested() { BODY }; }",
        "enum Use implements Missing { ONE; BODY }",
        "record Use(int n) implements Missing { BODY }",
        "class Use extends Mid { BODY } class Mid extends Use {}",
    ] {
        let source = format!(
            "package app; import api.View; {}",
            caller.replace("BODY", "void run(View v) { v.render(); }")
        );
        list(&index(&source, TYPES), &source, "v.render");
    }
}

#[test]
fn an_indexed_ancestry_preserves_declared_interface_methods() {
    let source = "package app; import api.View; import lib.Middle;
        class Use extends Middle {
            void run(View v) { v.render(); }
        }";
    let mut idx = index(source, TYPES);
    insert(
        &mut idx,
        "lib/Middle.java",
        "package lib; import java.util.EventListener;
         public abstract class Middle extends Foundation implements Listener<String> {}
         interface Listener<T> extends EventListener {}",
    );
    list(&idx, source, "v.render");
    insert(
        &mut idx,
        "lib/Foundation.java",
        "package lib; class Foundation {}",
    );
    jump(&idx, source, "v.render", "api/View.java", 4);
}

#[test]
fn package_components_ignore_spaces_newlines_and_comments() {
    for package in [
        "my . app",
        "my.\napp",
        "my./*another.name*/app",
        "my /*a*/ . // b\n app",
    ] {
        let source = "package my.app; import api.*; class Use { void run(View v) { v.render(); } }";
        let mut idx = index(source, TYPES);
        let sibling = format!("package {package};\nclass View {{ void render() {{}} }}");
        insert(&mut idx, "src/View.java", &sibling);
        jump(
            &idx,
            source,
            "v.render",
            "src/View.java",
            sibling.lines().count() as u32,
        );
    }
}

#[test]
fn an_unreadable_package_does_not_hand_a_method_to_a_wildcard() {
    let source = "package my.app; import api.*; class Use { void run(View v) { v.render(); } }";
    let mut idx = index(source, TYPES);
    insert(
        &mut idx,
        "src/View.java",
        r"package my./*\u0061*/app;
        class View { void render() {} }",
    );
    list(&idx, source, "v.render");
}

#[test]
fn a_base_name_can_itself_be_inherited() {
    let source = "package app; import api.View;
        class Parent {}
        class Root { static class Parent extends missing.Library {} }
        class Use extends Root {
            class Inner extends Parent { void run(View v) { v.render(); } }
        }";
    list(&index(source, TYPES), source, "v.render");
}

#[test]
fn a_known_external_base_needs_exact_identity_and_package_coverage() {
    for (base, relation) in [
        ("java.util.EventListener", "implements"),
        ("javax.servlet.http.HttpServlet", "extends"),
        ("javax.portlet.GenericPortlet", "extends"),
        ("java.io.Serializable", "implements"),
        ("javax.servlet.jsp.tagext.TagSupport", "extends"),
        ("junit.framework.TestCase", "extends"),
    ] {
        let (package, name) = base.rsplit_once('.').unwrap();
        let source = format!(
            "package app; import api.View; import {base};
             abstract class Use {relation} {name} {{ void run(View v) {{ v.render(); }} }}"
        );
        let mut exact = index(&source, TYPES);
        jump(&exact, &source, "v.render", "api/View.java", 4);
        let other = source.replace(base, &format!("other.{name}"));
        list(&index(&other, TYPES), &other, "v.render");

        let mut skipped = SkippedJava::default();
        skipped.record(
            Grammar::Java,
            Some(format!("package {package};").as_bytes()),
        );
        exact.incomplete = true;
        exact.set_skipped_java(skipped);
        list(&exact, &source, "v.render");
        exact.incomplete = false;
        let kind = if relation == "implements" {
            "interface"
        } else {
            "class"
        };
        insert(
            &mut exact,
            &format!("{name}.java"),
            &format!("package {package}; public {kind} {name} extends missing.Base {{}}"),
        );
        list(&exact, &source, "v.render");
    }
}

#[test]
fn known_anonymous_and_record_bases_keep_ordinary_cards() {
    let source = "package app; import api.View;
        interface Marker {}
        class Use {
            Object o = new Object() { void run(View v) { v.render(); } };
            Marker m = new Marker() { void run(View w) { w.render(); } };
        }
        record Pair(int n) implements Marker { void run(View p) { p.render(); } }
        enum Choice implements Marker { A; void run(View c) { c.render(); } }";
    let idx = index(source, TYPES);
    for site in ["v.render", "w.render", "p.render", "c.render"] {
        jump(&idx, source, site, "api/View.java", 4);
    }
}

#[test]
fn inherited_annotation_types_can_shadow_a_class() {
    let source = "package app; import api.View;
        interface Contract { @interface View { int render(); } }
        record Use(int n) implements Contract { void run(View v) { v.render(); } }";
    list(&index(source, TYPES), source, "v.render");
}

#[test]
fn formatted_imports_and_skipped_package_headers_use_the_same_identity() {
    for import in ["my /* note */ . app.View", "my.\napp. *"] {
        let source = format!(
            "package client; import {import}; class Use {{ void run(View v) {{ v.render(); }} }}"
        );
        let mut idx = index(
            &source,
            &[(
                "View.java",
                "package my.app; public interface View { void render(); }",
            )],
        );
        jump(&idx, &source, "v.render", "View.java", 1);
        let mut skipped = SkippedJava::default();
        skipped.record(Grammar::Java, Some(b"package my./* gap */app; // \xe9"));
        idx.incomplete = true;
        idx.set_skipped_java(skipped);
        list(&idx, &source, "v.render");
    }
}

#[test]
fn inheritance_work_is_bounded_across_indirect_bases() {
    let mut declarations = String::from("interface B0 {}");
    for n in 1..=16 {
        declarations.push_str(&format!(" interface B{n} extends B{} {{}}", n - 1));
    }
    let source = format!(
        "package app; import api.View; {declarations}
        class A implements B15 {{ void show(View a) {{ a.render(); }} }}
        class B implements B16 {{ void show(View b) {{ b.render(); }} }}"
    );
    let idx = index(&source, TYPES);
    jump(&idx, &source, "a.render", "api/View.java", 4);
    list(&idx, &source, "b.render");
}

#[test]
fn an_enum_inherits_enum_desc_even_without_an_implements_clause() {
    let source = "class EnumDesc<E> { String constantName() { return null; } }
        enum Use {
            ONE;
            void show(EnumDesc<Use> d) { d.constantName(); }
        }
        class Other { void show(EnumDesc<Use> e) { e.constantName(); } }";
    let idx = index(source, &[]);
    list(&idx, source, "d.constantName");
    jump(&idx, source, "e.constantName", CALLER, 1);
}

#[test]
fn a_skipped_file_can_rule_out_a_duplicate_of_an_indexed_base() {
    let source = "package app; import api.View; import lib.Base;
        class Use extends Base { void run(View v) { v.render(); } }";
    let check = |skipped: &[&[u8]], direct: bool| {
        let mut idx = index(source, TYPES);
        insert(
            &mut idx,
            "lib/Base.java",
            "package lib; public class Base {}",
        );
        let mut coverage = SkippedJava::default();
        for file in skipped {
            coverage.record(Grammar::Java, Some(file));
        }
        idx.incomplete = true;
        idx.set_skipped_java(coverage);
        if direct {
            jump(&idx, source, "v.render", "api/View.java", 4);
        } else {
            list(&idx, source, "v.render");
        }
    };
    let unrelated = &b"package lib; class Other { String s = \"caf\xe9\"; }"[..];
    check(&[unrelated], true);
    check(
        &[b"package lib; /* caf\xe9 */ class Other extends Base {}"],
        true,
    );
    check(&[b"package lib; class Base {} // caf\xe9"], false);
    check(
        &[b"package lib; class Other {} class Base {} // caf\xe9"],
        false,
    );
    check(&[b"package lib; class Other { // caf\xe9"], false);
    check(&[b"package lib; class Oth\xe9r {}"], false);
    check(
        &[b"package lib; class Other {} // \xe9 \\u000a class Base {}"],
        false,
    );
    check(
        &[b"package lib; class Other {} // \xe9\rclass Base {}"],
        false,
    );
    check(&[b"package l\xe2\x80\x8cib; class Base {} // \xe9"], false);
    check(&[unrelated, b"package lib; class Base {} // \xe9"], false);
    check(&[b"package lib; class Base {} // \xe9", unrelated], false);
    check(
        &[b"package lib; class Other {} // \xe9\0 class Base {}"],
        false,
    );
    check(&[b"package api; class Other {} // \xe9"], false);
    let mut long = unrelated.to_vec();
    long.resize(32 * 1024, b' ');
    long.extend_from_slice(b"class Base {}");
    check(&[&long], false);
}

#[test]
fn anonymous_fields_of_annotation_types_do_not_declare_package_siblings() {
    let source = "package web; import api.*;
        @interface Config {
            Object config = new Object() {
                class View { void render() {} }
            };
        }
        class Use { void run(View v) { v.render(); } }";
    jump(
        &index(source, TYPES),
        source,
        "v.render",
        "api/View.java",
        4,
    );
}

#[test]
fn an_unknown_package_can_hide_an_implicit_platform_base() {
    let source = "package my.app; import api.View;
        class Use extends Object { void run(View v) { v.render(); } }";
    let mut idx = index(source, TYPES);
    insert(
        &mut idx,
        "Object.java",
        r"package my./*\u0061*/app;
        public class Object extends lib.Base {}",
    );
    list(&idx, source, "v.render");
}

#[test]
fn an_on_demand_import_can_supply_the_first_type_in_a_qualified_name() {
    let caller = "package test; import library.*; class Use {
        void run(api.View v) {
            v.render();
            var local = new api.View();
            local.render();
            new api.View().render();
        }
    }";
    let view = (
        "api/View.java",
        "package api; public class View { public void render() {} }",
    );
    let tool = ("library/Tool.java", "package library; public class Tool {}");
    let member = "package library; public class Tools {
        public static class api { public static class View { public void render() {} } }
    }";
    let prefix = "package library; public class api {
        public static class View { public void render() {} }
    }";
    let sites = ["v.render", "local.render", "new api.View().render"];
    let source = caller.replace("library.*", "java.lang.*");
    let clear = index(&source, &[view, tool]);
    for site in sites {
        jump(&clear, &source, site, view.0, 1);
    }
    // A dependency can supply library.api even if the snapshot already
    // contains other files in library.
    for (import, path, declaration) in [
        ("library.*", tool.0, tool.1),
        ("library.*", "library/package-info.java", "package library;"),
        ("library.*", "library/api.java", prefix),
        ("library.Tools.*", "library/Tools.java", member),
        ("static library.Tools.*", "library/Tools.java", member),
        ("missing.*", tool.0, tool.1),
    ] {
        let source = caller.replace("library.*", import);
        let idx = index(&source, &[view, (path, declaration)]);
        for site in sites {
            list(&idx, &source, site);
        }
    }

    let disconnected = index(
        caller,
        &[
            view,
            ("module-info.java", "module app { requires external; }"),
            (
                "other/module-info.java",
                "module other { exports library; }",
            ),
            ("other/library/Tool.java", tool.1),
        ],
    );
    list(&disconnected, caller, "v.render");

    // Separate source roots can make the wildcard target look like a
    // package as well as a class. The member type still needs considering.
    let source = caller.replace("library.*", "library.Tools.*");
    let mixed = index(
        &source,
        &[
            view,
            ("library/Tools.java", member),
            (
                "other/Marker.java",
                "package library.Tools; class Marker {}",
            ),
        ],
    );
    list(&mixed, &source, "v.render");
}

#[test]
fn implicit_platform_types_can_hide_packages_and_compete_with_wildcards() {
    let source = "package app; class Use { void run(Thread.State s) { s.name(); } }";
    let state = (
        "Thread/State.java",
        "package Thread; public class State { public void name() {} }",
    );
    list(&index(source, &[state]), source, "s.name");

    for name in [
        "String",
        "Module",
        "Record",
        "ProcessBuilder",
        "IllegalAccessError",
    ] {
        let caller = format!(
            "package app; import model.*; class Use {{ void run({name} v) {{ v.show(); }} }}"
        );
        let model = format!("package model; public class {name} {{ public void show() {{}} }}");
        let path = format!("model/{name}.java");
        let files = &[(path.as_str(), model.as_str())];
        list(&index(&caller, files), &caller, "v.show");
        let explicit = caller.replace('*', name);
        jump(&index(&explicit, files), &explicit, "v.show", &path, 1);
        let sibling = caller.replace("package app", "package model");
        jump(&index(&sibling, files), &sibling, "v.show", &path, 1);
    }

    let caller = "package app; import api.*; class Use { void show(View v) { v.render(); } }";
    let platform = (
        "java/lang/View.java",
        "package java.lang; public class View {}",
    );
    list(&index(caller, &[TYPES[0], platform]), caller, "v.render");
}

#[test]
fn labels_can_carry_a_pattern_binding_or_allow_a_break_to_bypass_it() {
    for statement in [
        "one: two: if (!(x instanceof B v)) return;",
        "check: if (x instanceof B v) {} else return;",
        "check: while (!(x instanceof B v)) return;",
        "check: for (; !(x instanceof B v); ) return;",
        "check: do {} while (!(x instanceof B v));",
        "check: while (!(x instanceof B v)) break check;",
        "check: if (!(x instanceof B v)) break check;",
    ] {
        let source = format!(
            "class A {{ void render() {{}} }}
             class B {{ void render() {{}} }}
             class Use {{
                 A v;
                 void show(Object x) {{
                     {{ {statement} v.render(); this.v.render(); }}
                     v.render(/* outside */);
                 }}
             }}"
        );
        let idx = index(&source, &[]);
        list(&idx, &source, "v.render()");
        jump(&idx, &source, "this.v.render", CALLER, 1);
        jump(&idx, &source, "v.render(/* outside", CALLER, 1);
    }
}

#[test]
fn initializer_calls_use_method_names_even_when_the_local_is_already_in_scope() {
    let source = "class Use {
        static int count() { return 1; }
        View view() { return new View(); }
        int read() { return 1; }
        int read(int n) { return n; }
        void run() {
            int count = count();
            try (View view = view()) { view.render(); }
            int read = read(1);
        }
        int count;
        void check(boolean count) { if (count) count(/* again */); }
    }
    class View implements AutoCloseable {
        void render() {}
        public void close() {}
    }";
    let mut idx = index(source, &[]);
    jump(&idx, source, "count();", CALLER, 2);
    jump(&idx, source, "count(/* again", CALLER, 2);
    jump(&idx, source, "view())", CALLER, 3);
    jump(&idx, source, "view.render", CALLER, 15);
    for (incomplete, site, expected, lines) in [
        (false, "read(1)", Badge::Scoped, [4, 5]),
        (true, "count();", Badge::BestMatches, [2, 11]),
    ] {
        idx.incomplete = incomplete;
        for answer in answers(&idx, source, site) {
            let Answer::Matches { badge, targets, .. } = answer else {
                panic!("{answer:?}");
            };
            assert_eq!(badge, expected);
            assert_eq!(
                targets.iter().map(|t| t.span.line).collect::<Vec<_>>(),
                lines
            );
        }
    }
}

#[test]
fn ignoring_an_initializer_local_must_not_promote_a_field_or_type_to_a_method() {
    let source = "package app; import api.read;
        class Use extends Base {
            int count;
            void run() {
                int count = count();
                int read = read();
                int size = size();
            }
        }
        class Base { int count() { return 1; } int read() { return 2; } int size() { return 3; } }";
    let idx = index(
        source,
        &[
            ("api/read.java", "package api; public class read {}"),
            ("app/size.java", "package app; class size {}"),
        ],
    );
    for call in ["count();", "read();", "size();"] {
        list(&idx, source, call);
    }
}

#[test]
fn an_initializer_can_call_an_inherited_overload() {
    let source = "class Base {
        int run() { return 1; }
        int read(String text) { return 2; }
    }
    class Use extends Base {
        int run(int n) { return n; }
        int read(Object value) { return 3; }
        void example() {
            int run = run();
            int read = read(\"a\");
        }
    }";
    let idx = index(source, &[]);
    for (site, lines) in [("run();", [2, 6]), ("read(\"a\")", [3, 7])] {
        let [link, lookup] = answers(&idx, source, site);
        assert!(matches!(link, Answer::NameOnly), "{link:?}");
        let Answer::Matches { targets, .. } = lookup else {
            panic!("{lookup:?}");
        };
        assert_eq!(
            targets.iter().map(|t| t.span.line).collect::<Vec<_>>(),
            lines
        );
    }
}

#[test]
fn anonymous_methods_can_bind_locally_even_in_a_partial_index() {
    let source = "class Base { int read() { return 1; } }
    class Use { void run() {
        new Base() {
            int read(int n) { return n; }
            int count() { return 2; }
            void check() { int read = read(); int count = count(); }
        }.check();
    } }";
    let mut idx = index(source, &[]);
    idx.incomplete = true;
    list(&idx, source, "read();");
    for answer in answers(&idx, source, "count();") {
        assert!(matches!(answer, Answer::Jump { target, .. } if target.span.line == 5));
    }
}

#[test]
fn a_java_local_shadows_the_field_starting_in_its_own_initializer() {
    let source = "class A { A render() { return this; } }
        class B implements AutoCloseable {
            B render() { return this; }
            public void close() {}
        }
        class Use {
            A v;
            B combine(B a, B b) { return b; }
            void run() {
                v.render(/* before */);
                B v = combine(v = new B(), v.render(/* argument */));
                this.v.render();
            }
            void runAgain() {
                for (B v = (v = new B()) != null ? v.render(/* conditional */) : null;
                     v != null; v = null) {}
                v.render(/* after */);
            }
            void withResource() {
                try (B v = true ? new B() : v.render(/* resource */)) {
                    v.render(/* body */);
                } finally {
                    v.render(/* finally */);
                }
            }
            void unknown() { var v = factory(v.render(/* unknown */)); }
        }";
    let idx = index(source, &[]);
    for site in [
        "v.render(/* argument",
        "v.render(/* conditional",
        "v.render(/* resource",
        "v.render(/* body",
    ] {
        jump(&idx, source, site, CALLER, 3);
    }
    for site in [
        "v.render(/* before",
        "this.v.render",
        "v.render(/* after",
        "v.render(/* finally",
    ] {
        jump(&idx, source, site, CALLER, 1);
    }
    list(&idx, source, "v.render(/* unknown");
}

#[test]
fn untranslated_java_escapes_can_hide_siblings_members_and_overloads() {
    let caller = "package test; import api.*; class Use { void show(View v) { v.render(); } }";
    for sibling in [
        r"package test; class V\u0069ew { void render() {} }",
        r"package test; // \uuuu000a class View { void render() {} }",
        r"// \u000a package test; class View { void render() {} }",
    ] {
        list(
            &index(caller, &[TYPES[0], ("Sibling.java", sibling)]),
            caller,
            "v.render",
        );
    }
    let caller = r"class View { void render() {} }
        class Use {
            // \u000a class View { void render() {} }
            void show(View v) { v.render(); }
        }";
    list(&index(caller, &[]), caller, "v.render");

    let caller = r#"package test; import api.View;
        class Use { void show(View v) { v.render("text"); } }"#;
    for hidden in [
        r"// \u000D public void render(String text) {}",
        r#"String s = "\u0022; public void render(String text) {} //";"#,
        r"/* \u002a/ public void render(String text) {} /* */",
    ] {
        let owner = format!(
            "package api; public class View {{
            public void render(int n) {{}}
            {hidden}
        }}"
        );
        list(
            &index(caller, &[("api/View.java", &owner)]),
            caller,
            "v.render",
        );
    }
}

#[test]
fn ordinary_literal_escapes_and_unrelated_packages_do_not_hide_declarations() {
    let source = r#"package app; import api.View;
        class Use {
            String label = "Z\u00fcrich", text = "\\u0022";
            char zero = '\u0000';
            void show(View v) { v.render(); }
        }"#;
    let other = ("Other.java", r"package other; class V\u0069ew {}");
    jump(
        &index(source, &[TYPES[0], other]),
        source,
        "v.render",
        "api/View.java",
        4,
    );
}

#[test]
fn a_switch_group_limits_local_types_but_not_ordinary_variables() {
    let source = "package test; import app.View;
        class Use { void show(int n) {
            switch (n) {
                case 1:
                    class View { void render() {} }
                    View first = new View();
                    first.render(/* here */);
                default:
                    first = null;
                    first.render(/* later */);
                    View next = new View();
                    next.render();
                    var local = new View();
                    local.render();
                    new View().render();
            }
        } }";
    let idx = index(source, TYPES);
    for site in ["first.render(/* here", "first.render(/* later"] {
        jump(&idx, source, site, CALLER, 5);
    }
    for site in ["next.render", "local.render", "new View().render"] {
        jump(&idx, source, site, "app/View.java", 2);
    }

    let source = "class View { int value() { return 0; } }
        class Use { int show(int n) {
            return switch (n) {
                case 1:
                    interface View { int value(); }
                    View one = () -> 1;
                    yield one.value();
                default:
                    yield new View().value();
            };
        } }";
    let idx = index(source, &[]);
    jump(&idx, source, "one.value", CALLER, 5);
    jump(&idx, source, "new View().value", CALLER, 1);
}

#[test]
fn a_type_can_own_an_intermediate_part_of_a_package_path() {
    // Separate modules can use the same name for a type and a package.
    let view = (
        "other/View.java",
        "package lib.Widgets.Pages; public class View { public void render() {} }",
    );
    let widgets = "package lib; public class Widgets {
        public static class Pages { public static class View { public void render() {} } }
    }";
    for (import, ty) in [
        ("import lib.Widgets.Pages.View;", "View"),
        ("import lib.Widgets.Pages.*;", "View"),
        ("", "lib.Widgets.Pages.View"),
    ] {
        let source = format!(
            "package app; {import} class Use {{
                void run({ty} v) {{
                    v.render();
                    var local = new {ty}();
                    local.render();
                    new {ty}().render();
                }}
            }}"
        );
        let clear = index(&source, &[view]);
        let conflict = index(&source, &[view, ("lib/Widgets.java", widgets)]);
        let unknown = index(
            &source,
            &[
                view,
                (
                    "Widgets.java",
                    "package lib; package bad; public class Widgets {}",
                ),
            ],
        );
        let mut partial = index(&source, &[view]);
        let mut skipped = SkippedJava::default();
        skipped.record(
            Grammar::Java,
            Some(b"package lib; public class Widgets {} // \xe9"),
        );
        partial.incomplete = true;
        partial.set_skipped_java(skipped);
        for site in ["v.render", "local.render", &format!("new {ty}().render")] {
            jump(&clear, &source, site, view.0, 1);
            list(&conflict, &source, site);
            list(&unknown, &source, site);
            list(&partial, &source, site);
        }
    }
}

#[test]
fn java_ignorable_characters_can_hide_declarations() {
    let caller = "package test; import api.*; class Use { void show(View v) { v.render(); } }";
    for ch in [
        '\u{200c}',
        '\u{200d}',
        '\u{ad}',
        '\u{e0001}',
        '\u{7f}',
        '\u{8}',
        '\u{9f}',
    ] {
        let sibling = format!("package test; class Vi{ch}ew {{ void render() {{}} }}");
        list(
            &index(caller, &[TYPES[0], ("Sibling.java", &sibling)]),
            caller,
            "v.render",
        );
    }
    let source = "class A { void render() {} }
        class B { void render() {} }
        class Use {
            A view;
            void show(B vi\u{200c}ew) { view.render(); }
        }";
    list(&index(source, &[]), source, "view.render");

    let caller = "package test; import api.View;
        class Use { void show(View v) { v.render(\"hello\"); } }";
    let owner = "package api; public class View {
        public void render(int n) {}
        public void ren\u{200d}der(String s) {}
    }";
    list(&index(caller, &[("View.java", owner)]), caller, "v.render");
}

#[test]
fn a_bare_carriage_return_can_end_a_java_line_comment_early() {
    let caller = "package test; import api.*; class Use { void show(View v) { v.render(); } }";
    for sibling in [
        "package test; // note\rclass View { void render() {} }",
        "package test; // note\rclass Vi\u{200c}ew { void render() {} }",
        "package test; class Other {} // note\rclass View { void render() {} }",
    ] {
        list(
            &index(caller, &[TYPES[0], ("Sibling.java", sibling)]),
            caller,
            "v.render",
        );
    }
    let caller = "package test; import api.View;
        class Use { void show(View v) { v.render(\"hello\"); } }";
    let owner = "package api; public class View {
        public void render(int n) {}
        // note\rpublic void render(String s) {}
    }";
    list(&index(caller, &[("View.java", owner)]), caller, "v.render");
}

#[test]
fn harmless_characters_and_unrelated_packages_keep_method_cards() {
    let source = "package test; import api.View; // a\u{200c}b\r\n\
        class Use {
            String text = \"a\u{200d}b\";
            /* a\rb */
            void show(View café) { café.render(); }
        }";
    let unrelated = [
        TYPES[0],
        ("Other.java", "package other; class Vi\u{200c}ew {}"),
        ("Extra.java", "package extra; // note\rclass View {}"),
        (
            "Page.java",
            "package api;\rpublic class Page {\r// note\rvoid render() {}\r}",
        ),
    ];
    jump(
        &index(source, &unrelated),
        source,
        "café.render",
        "api/View.java",
        4,
    );
}

#[test]
fn another_source_root_can_share_the_unnamed_package() {
    let api = (
        "api/View.java",
        "package api; public class View { public void render() {} }",
    );
    for (import, ty, sibling) in [
        ("import api.*;", "View", "class View { void render() {} }"),
        (
            "",
            "api.View",
            "class api { static class View { void render() {} } }",
        ),
    ] {
        let source = format!(
            "{import} class Use {{ void run({ty} v) {{
            v.render();
            new {ty}().render();
            var copy = new {ty}();
            copy.render();
        }} }}"
        );
        let mut idx = index(&source, &[api]);
        let constructor = format!("new {ty}().render");
        let sites = ["v.render", &constructor, "copy.render"];
        for site in sites {
            jump(&idx, &source, site, api.0, 1);
        }
        insert(&mut idx, "other/Types.java", sibling);
        for site in sites {
            list(&idx, &source, site);
        }
    }
    let source = "import api.View; class Use { void run(View v) { v.render(); } }";
    let explicit = index(
        source,
        &[api, ("other/View.java", "class View { void render() {} }")],
    );
    jump(&explicit, source, "v.render", api.0, 1);
}

#[test]
fn a_compact_source_file_does_not_declare_package_siblings() {
    let source = "import api.*; class Use { void run(View v) { v.render(); } }";
    for helper in [
        "void main() {} public class View { public void render() {} }",
        "class View { void render() {} } void main() {}",
        "int count; interface View { void render(); } void main() {}",
    ] {
        let idx = index(source, &[TYPES[0], ("app/Helper.java", helper)]);
        jump(&idx, source, "v.render", "api/View.java", 4);
    }
    let plain = index(
        source,
        &[
            TYPES[0],
            ("app/Helper.java", "class View { void render() {} }"),
        ],
    );
    jump(&plain, source, "v.render", "app/Helper.java", 1);
}

#[test]
fn a_separately_compiled_compact_class_can_hide_a_package_or_wildcard() {
    let helper = "void main() {} public void render() {}
        public static class View { public void render() {} }";
    for (source, path, target) in [
        (
            "class Use { void run(Helper.View v) { v.render(); } }",
            "Helper/View.java",
            "package Helper; public class View { public void render() {} }",
        ),
        (
            "import api.*; class Use { void run(Helper v) { v.render(); } }",
            "api/Helper.java",
            "package api; public class Helper { public void render() {} }",
        ),
    ] {
        let mut idx = index(source, &[(path, target), ("app/Other.java", helper)]);
        jump(&idx, source, "v.render", path, 1);
        insert(&mut idx, "main/Helper.java", helper);
        list(&idx, source, "v.render");
    }
}

#[test]
fn a_legacy_type_named_var_can_hide_constructor_inference() {
    let page = (
        "model/Page.java",
        "package model; public class Page extends var { public void render() {} }",
    );
    let contract = (
        "model/var.java",
        "package model; public class var implements AutoCloseable { public void render() {} public void close() {} }",
    );
    for imports in [
        "package model;",
        "import model.*;",
        "import model.Page; import model.var;",
    ] {
        let source = format!(
            "{imports} class Use {{ void run() {{
            var v = new Page();
            v.render();
            v = new var();
            v.render(/* reassigned */);
            try (var r = new Page()) {{ r.render(); }}
            new Page().render();
        }} }}"
        );
        let idx = index(&source, &[page, contract]);
        for site in ["v.render()", "v.render(/* reassigned", "r.render"] {
            list(&idx, &source, site);
        }
        jump(&idx, &source, "new Page().render", page.0, 1);
    }
    let source = "import model.*; class Use { void run() { var v = new Page(); v.render(); } }";
    // An external model.var can be the declared type of the variable.
    list(&index(source, &[page]), source, "v.render");
    let inferred = index(
        source,
        &[
            (
                page.0,
                "package model; public class Page { public void render() {} }",
            ),
            (
                "elsewhere/var.java",
                "package elsewhere; public class var {}",
            ),
        ],
    );
    jump(&inferred, source, "v.render", page.0, 1);
}

#[test]
fn type_arguments_on_var_always_describe_an_explicit_type() {
    let source = "class var<T> { void render() {} }
        class Page extends var<String> { public void render() {} }
        class Use { void show() { var<String> v = new Page(); v.render(); } }";
    jump(&index(source, &[]), source, "v.render", CALLER, 1);
}

#[test]
fn local_and_inherited_types_named_var_can_supply_the_contract() {
    for source in [
        "class Use { void f() {
            class var { void render() {} }
            class Page extends var { void render() {} }
            var v = new Page(); v.render();
        } }",
        "class Base { static class var { void render() {} } }
        class Use extends Base {
            static class Page extends var { void render() {} }
            void f() { var v = new Page(); v.render(); }
        }",
    ] {
        list(&index(source, &[]), source, "v.render");
    }
}

#[test]
fn an_external_member_type_can_share_a_path_with_an_exported_package() {
    for (import, ty) in [
        ("import javax.swing.RowFilter.Entry;", "Entry"),
        ("", "javax.swing.RowFilter.Entry"),
    ] {
        let source = format!(
            "package app; {import} class Use {{
            int run({ty} v) {{ return v.getValueCount(); }}
        }}"
        );
        // Even if both modules are readable, javac selects RowFilter$Entry.
        for requires in ["", "requires other;"] {
            let caller = format!("module caller {{ requires java.desktop; {requires} }}");
            let idx = index(
                &source,
                &[
                    ("module-info.java", &caller),
                    (
                        "other/module-info.java",
                        "module other { exports javax.swing.RowFilter; }",
                    ),
                    (
                        "other/javax/swing/RowFilter/Entry.java",
                        "package javax.swing.RowFilter; public class Entry { public int getValueCount() { return 7; } }",
                    ),
                ],
            );
            list(&idx, &source, "v.getValueCount");
        }
    }
}

#[test]
fn saved_module_descriptors_must_connect_the_caller_and_owner_on_each_side() {
    let source = "package app; import api.View; class Use { void run(View v) { v.render(); } }";
    let caller = Grammar::Java
        .symbols(source, Instant::now() + Duration::from_secs(2))
        .unwrap();
    let caller = std::sync::Arc::new(caller);
    let owner = "lib/api/View.java";
    let side = |requires: &str, exports: &str, reverse: bool| {
        let mut idx = Index::default();
        idx.insert(CALLER.into(), caller.clone(), false);
        if reverse {
            insert(&mut idx, owner, TYPES[0].1);
        }
        insert(
            &mut idx,
            "module-info.java",
            &format!("module example.app {{ {requires} }}"),
        );
        insert(
            &mut idx,
            "lib/module-info.java",
            &format!("module example.lib {{ {exports} }}"),
        );
        if !reverse {
            insert(&mut idx, owner, TYPES[0].1);
        }
        idx
    };
    let requires = "requires example.lib;";
    let exports = "exports api;";
    let connected = side(requires, exports, true);
    let disconnected = side("", exports, false);
    jump(&connected, source, "v.render", owner, 4);
    list(&disconnected, source, "v.render");
    let qualified = side(
        "requires static example /* library */ .lib;",
        "exports api to another.app, example.app;",
        false,
    );
    jump(&qualified, source, "v.render", owner, 4);
    for hidden in ["", "opens api;", "exports api to another.app;"] {
        list(&side(requires, hidden, true), source, "v.render");
    }
    let mut duplicate = side(requires, exports, false);
    insert(
        &mut duplicate,
        "copy/module-info.java",
        "module example.lib {}",
    );
    list(&duplicate, source, "v.render");
    jump(&connected, source, "v.render", owner, 4);
}

#[test]
fn missing_enclosing_descriptors_do_not_put_separate_roots_in_one_module() {
    let source = "package app; import api.View; class Use {
        void run(View v, api.View other) { v.render(); other.render(); }
    }";
    let owner = "lib/api/View.java";
    let mut idx = index(source, &[(owner, TYPES[0].1)]);
    jump(&idx, source, "v.render", owner, 4);
    jump(&idx, source, "other.render", owner, 4);
    insert(
        &mut idx,
        "java9/module-info.java",
        "module app { requires external; }",
    );
    insert(&mut idx, "lib/java9/module-info.java", "module other {}");
    list(&idx, source, "v.render");
    list(&idx, source, "other.render");
}

#[test]
fn a_module_boundary_needs_two_unambiguous_descriptors() {
    let source = "package app; import api.View; class Use { void run(View v) { v.render(); } }";
    let mut idx = index(source, &[TYPES[0]]);
    insert(
        &mut idx,
        "module-info.java",
        "module app { requires other; }",
    );
    jump(&idx, source, "v.render", TYPES[0].0, 4);
    insert(
        &mut idx,
        "api/module-info.java",
        "module lib {} module other { exports api; }",
    );
    list(&idx, source, "v.render");
    let mut lone = index(source, &[TYPES[0]]);
    insert(
        &mut lone,
        "api/module-info.java",
        "module other { exports api; }",
    );
    list(&lone, source, "v.render");
}

#[test]
fn a_descriptor_above_the_package_root_cannot_connect_separate_source_trees() {
    let source = "package app; import api.View; class Use {
        void show(View v) { v.render(); new api.View().render(); }
    }";
    let view = "package api; public class View { public void render() {} }";
    for root in ["lib/src/main/java", "lib/generated", "lib/tests", "lib"] {
        let path = format!("{root}/api/View.java");
        let mut idx = index(source, &[(&path, view)]);
        insert(&mut idx, "module-info.java", "module outer {}");
        insert(
            &mut idx,
            "lib/src/main/java9/module-info.java",
            "module independent {}",
        );
        for call in ["v.render", "new api.View().render"] {
            list(&idx, source, call);
        }
        insert(
            &mut idx,
            &format!("{root}/module-info.java"),
            "module lib { exports api; }",
        );
        list(&idx, source, "v.render");
    }
}

#[test]
fn a_shared_ancestor_is_not_the_module_of_either_split_root() {
    let source = "package app; import api.View; class Use { void run(View v) { v.render(); } }";
    let caller = "project/caller/src/main/java/app/Use.java";
    let owner = "project/lib/generated/api/View.java";
    let mut idx = Index::default();
    insert(&mut idx, caller, source);
    insert(&mut idx, owner, TYPES[0].1);
    insert(
        &mut idx,
        "project/caller/src/main/java9/module-info.java",
        "module caller {}",
    );
    insert(
        &mut idx,
        "project/lib/src/module-info.java",
        "module lib {}",
    );
    let col = source.find("v.render").unwrap() as u32 + 3;
    for outer in [false, true] {
        if outer {
            insert(&mut idx, "project/module-info.java", "module project {}");
        }
        let link = idx
            .links(caller)
            .find(|l| l.span.columns[0] == col)
            .unwrap();
        assert!(matches!(link.answer, Answer::NameOnly));
        let Answer::Matches {
            badge: Badge::BestMatches,
            targets,
            truncated: false,
        } = idx.lookup(caller, 1, col)
        else {
            panic!("expected candidates")
        };
        assert_eq!(targets.len(), 1);
        assert_eq!((targets[0].path, targets[0].span.line), (owner, 4));
    }
}

#[test]
fn a_transitive_dependency_can_supply_a_member_type_at_a_package_prefix() {
    let owner = "adapter/javax/swing/JPopupMenu/Separator.java";
    for (import, ty) in [
        ("import javax.swing.JPopupMenu.Separator;", "Separator"),
        ("import javax.swing.JPopupMenu.*;", "Separator"),
        ("", "javax.swing.JPopupMenu.Separator"),
    ] {
        let source = format!(
            "package app; {import} class Use {{
            void run({ty} v) {{
                v.getUIClassID();
                {ty} copy = new {ty}();
                copy.getUIClassID();
                var local = new {ty}();
                local.getUIClassID();
                new {ty}().getUIClassID();
            }}
        }}"
        );
        for requires in [
            "",
            "requires static java.logging;",
            "requires transitive java.desktop;",
            "requires static /* optional */ transitive java.desktop;",
            "requires transitive static bridge;",
        ] {
            let descriptor =
                format!("module adapter {{ {requires} exports javax.swing.JPopupMenu; }}");
            let idx = index(
                &source,
                &[
                    ("module-info.java", "module caller { requires adapter; }"),
                    (
                        owner,
                        "package javax.swing.JPopupMenu; public class Separator { public int getUIClassID() { return 3; } }",
                    ),
                    ("adapter/module-info.java", &descriptor),
                    (
                        "bridge/module-info.java",
                        "module bridge { requires transitive java.desktop; }",
                    ),
                ],
            );
            for call in [
                "v.getUIClassID",
                "copy.getUIClassID",
                "local.getUIClassID",
                "().getUIClassID",
            ] {
                if !requires.contains("transitive") {
                    jump(&idx, &source, call, owner, 1);
                } else {
                    list(&idx, &source, call);
                }
            }
        }
    }
}

#[test]
fn java_base_can_supply_a_member_type_even_without_a_requires_clause() {
    for (pkg, name) in [
        (
            "javax.security.auth.login.AppConfigurationEntry",
            "LoginModuleControlFlag",
        ),
        ("java.util.Map", "Entry"),
        ("javax.net.ssl.SSLEngineResult", "Status"),
        ("javax.crypto.KEM", "Encapsulator"),
    ] {
        for import in [
            format!("import {pkg}.{name};"),
            format!("import {pkg}.*;"),
            String::new(),
        ] {
            let ty = if import.is_empty() {
                format!("{pkg}.{name}")
            } else {
                name.into()
            };
            let source = format!(
                "package app; {import} class Use {{ Object run({ty} v) {{ return v.toString(); }} }}"
            );
            let owner = format!("lib/{}/{name}.java", pkg.replace('.', "/"));
            let class = format!(
                "package {pkg}; public class {name} {{ public String toString() {{ return null; }} }}"
            );
            for base in ["", "requires java.base;"] {
                let idx = index(
                    &source,
                    &[
                        (
                            "module-info.java",
                            &format!("module caller {{ requires lib; {base} }}"),
                        ),
                        (
                            "lib/module-info.java",
                            &format!("module lib {{ exports {pkg}; }}"),
                        ),
                        (&owner, &class),
                    ],
                );
                list(&idx, &source, "v.toString");
            }
        }
    }
}

#[test]
fn a_sibling_type_cannot_promote_an_incompatible_bare_call() {
    for params in ["", "Object input", "Object... input"] {
        let source = format!(
            "package app;
            class Base {{ String read(String text) {{ return text; }} }}
            class Use extends Base {{
                int read({params}) {{ return 2; }}
                String run() {{ return read(\"abc\"); }}
            }}"
        );
        let idx = index(&source, &[("app/read.java", "package app; class read {}")]);
        let [link, lookup] = answers(&idx, &source, "read(\"abc\")");
        assert!(matches!(link, Answer::NameOnly), "{link:?}");
        let Answer::Matches {
            badge: Badge::BestMatches,
            targets,
            truncated: false,
        } = lookup
        else {
            panic!("{lookup:?}")
        };
        assert_eq!(
            targets
                .iter()
                .map(|t| (t.path, t.span.line))
                .collect::<Vec<_>>(),
            [(CALLER, 2), (CALLER, 4), ("app/read.java", 1)]
        );
    }
    let source = "package app; class Base { int read() { return 0; } } class Use extends Base {
        int read() { return 1; }
        int run() { return read(); }
    }";
    jump(
        &index(source, &[("app/read.java", "package app; class read {}")]),
        source,
        "read();",
        CALLER,
        2,
    );
}

#[test]
fn an_enum_constant_inherits_overloads_from_its_enum() {
    for (field, others) in [
        ("int read;", &[][..]),
        ("", &[("app/read.java", "package app; class read {}")][..]),
    ] {
        let source = format!(
            "package app;
            interface Base {{ default String read(String text) {{ return text; }} }}
            enum Use implements Base {{
                ONE {{
                    {field}
                    int read(Object value) {{ return 1; }}
                    String run() {{ return read(\"abc\"); }}
                }};
            }}"
        );
        list(&index(&source, others), &source, "read(\"abc\")");
    }
    let source = "package app; enum Use {
        ONE {
            int name;
            int name(String... args) { return 123; }
            String run() { return name(); }
            int size;
            int size() { return 3; }
            int count() { return size(); }
        };
    }";
    let idx = index(source, &[]);
    list(&idx, source, "name();");
    jump(&idx, source, "size();", CALLER, 7);
}

#[test]
fn a_record_accessor_takes_precedence_over_a_varargs_method() {
    for (nested, others) in [
        ("class label {}", &[][..]),
        ("", &[("app/label.java", "package app; class label {}")][..]),
    ] {
        for component in ["String label", "String... label"] {
            let source = format!(
                "package app;
                record Use(int id, {component}) {{
                    {nested}
                    int label(int... indices) {{ return 123; }}
                    Object run() {{ return label(); }}
                    int at() {{ return label(1); }}
                    class count {{}}
                    int count(int... indices) {{ return 0; }}
                    int size() {{ return count(); }}
                }}"
            );
            let idx = index(&source, others);
            list(&idx, &source, "label();");
            jump(&idx, &source, "label(1)", CALLER, 4);
            jump(&idx, &source, "count();", CALLER, 8);
        }
    }
}

#[test]
fn methods_in_another_compact_file_are_not_package_functions() {
    for field in ["int size;", ""] {
        let source = format!(
            "class Base {{ int size() {{ return 1; }} }}
            class Use extends Base {{
                {field}
                int run() {{ return size(); }}
            }}"
        );
        let idx = index(
            &source,
            &[(
                "app/Helper.java",
                "void main() {} String size() { return null; }",
            )],
        );
        list(&idx, &source, "size();");
    }
}

#[test]
fn anonymous_members_stay_inside_the_object_in_an_initializer() {
    for modifier in ["", "static"] {
        let source = format!(
            "class Use {{
                static String run() {{ return \"ok\"; }}
                static View view = new View();
                {modifier} {{
                    String before = run();
                    Runnable task = new Runnable() {{
                        public void run() {{ int inside = view; }}
                        int view;
                        void again() {{ run(); }}
                    }};
                    String after = run(/* later */);
                    View selected = view; // outer
                    view.render();
                }}
            }}
            class View {{ void render() {{}} }}"
        );
        let idx = index(&source, &[]);
        jump(&idx, &source, "run();", CALLER, 2);
        jump(&idx, &source, "run(/* later", CALLER, 2);
        jump(&idx, &source, "view.render", CALLER, 16);
        for (site, line) in [("view; }", 8), ("run(); }", 7), ("view; // outer", 3)] {
            for answer in answers(&idx, &source, site) {
                assert!(
                    matches!(&answer, Answer::Jump { target, .. } if target.span.line == line),
                    "{site}: {answer:?}"
                );
            }
        }
    }
}

#[test]
fn initializer_scopes_cannot_expose_an_unchecked_overload() {
    let methods = &[1, 3][..];
    // The fallback also lists member types after the methods.
    let with_member_type = &[1, 3, 5][..];
    let repeated = "{ int read = 1; }".repeat(8);
    for (declaration, expected) in [
        ("int read = 1;", methods),
        ("class read {}", methods),
        (repeated.as_str(), methods),
        ("Object o = new Object() { int read; };", methods),
        (
            "Object o = new Object() { class read {} };",
            with_member_type,
        ),
        (
            "Object o = new Object() { int read() { return 1; } };",
            methods,
        ),
    ] {
        let source = format!(
            "class Base {{ String read(String s) {{ return s; }} }}
            class Use extends Base {{
                int read(Object o) {{ return 1; }}
                String before() {{ return read(\"x\"); }}
                static {{ {declaration} }}
                String after() {{ return read(\"y\"); }}
            }}"
        );
        let idx = index(&source, &[]);
        for site in ["read(\"x\")", "read(\"y\")"] {
            let [link, lookup] = answers(&idx, &source, site);
            assert!(matches!(link, Answer::NameOnly), "{link:?}");
            let Answer::Matches {
                badge: Badge::BestMatches,
                targets,
                ..
            } = lookup
            else {
                panic!("{lookup:?}");
            };
            assert_eq!(
                targets.iter().map(|t| t.span.line).collect::<Vec<_>>(),
                expected
            );
        }
    }
}

#[test]
fn initializer_locals_cannot_hide_implicit_zero_argument_methods() {
    let source = "record Entry(String label) {
        static { int label = 1; }
        int label(int... indices) { return 1; }
        String text() { return label(); }
    }
    enum Use {
        ONE {
            { int name = 1; }
            int name(int... indices) { return 1; }
            String text() { return name(); }
        };
    }";
    let idx = index(source, &[]);
    for site in ["label();", "name();"] {
        list(&idx, source, site);
    }
}

fn ranked_lines(idx: &Index, source: &str, site: &str, lines: &[u32]) {
    let [link, lookup] = answers(idx, source, site);
    assert!(matches!(link, Answer::NameOnly), "{site}: {link:?}");
    let Answer::Matches {
        badge: Badge::BestMatches,
        targets,
        truncated: false,
    } = lookup
    else {
        panic!("{site}: {lookup:?}");
    };
    assert_eq!(
        targets.iter().map(|t| t.span.line).collect::<Vec<_>>(),
        lines,
        "{site}"
    );
}

#[test]
fn narrowing_an_initializer_does_not_turn_a_read_into_a_method_or_type() {
    for other in [
        "{ int read = 0; }",
        "static { class read {} }",
        "{ Object x = new Object() { int read; }; }",
        "static { Object x = new Object() { int read() { return 1; } }; }",
    ] {
        for member in ["int read() { return 2; }", "class read {}"] {
            let source = format!(
                "class Base {{ String read; }}
                class Use extends Base {{
                    {member}
                    String before() {{ return read /* first */; }}
                    {other}
                    String after() {{ return read /* later */; }}
                }}"
            );
            let idx = index(&source, &[]);
            for site in ["read /* first", "read /* later"] {
                ranked_lines(&idx, &source, site, &[1, 3]);
            }
        }
    }
    for source in [
        "record Use(String read) {
            int read(int i) { return i; }
            static { int read = 0; }
            String get() { return read; }
        }",
        "class Outer { String read;
            class Use { int read() { return 1; }
                { int read = 0; }
                String get() { return read; }
            }
        }",
    ] {
        let lines: &[u32] = if source.starts_with("record") {
            &[2]
        } else {
            &[1, 2]
        };
        ranked_lines(&index(source, &[]), source, "read; }", lines);
    }
}

#[test]
fn anonymous_objects_in_each_initializer_keep_their_own_value_bindings() {
    for (open, close) in [
        ("{", "}"),
        ("static {", "}"),
        ("void run() {", "}"),
        ("Use() {", "}"),
        ("", ""),
    ] {
        let source = format!(
            "class Base {{ String read; }}
            class Use {{
                static int read;
                {open}
                Object a = new Base() {{
                    {{ int read = 1; }}
                    String get() {{ return read /* inherited */; }}
                }};
                Object b = new Object() {{
                    int get() {{ return read /* own */; }}
                    int read;
                }};
                {close}
            }}"
        );
        let idx = index(&source, &[]);
        list(&idx, &source, "read /* inherited");
        for answer in answers(&idx, &source, "read /* own") {
            assert!(
                matches!(&answer, Answer::Jump { target, .. } if target.span.line == 11),
                "{answer:?}"
            );
        }
    }
}

#[test]
fn a_read_in_an_anonymous_body_cannot_assume_the_initializing_variable() {
    for statement in [
        "Base read = new Base() { BODY };",
        "try (Base read = new Base() { BODY }) {}",
    ] {
        let source = format!(
            "class Base implements AutoCloseable {{ String read; public void close() {{}} }}
            class Use {{ void run() {{
                {}
            }} }}",
            statement.replace("BODY", "String get() { return read; }")
        );
        ranked_lines(&index(&source, &[]), &source, "read; }", &[1]);
    }
}

#[test]
fn anonymous_members_inside_methods_do_not_escape_or_expose_an_overload() {
    for arg in ["", "int i"] {
        let source = format!(
            "class Use {{
            String read() {{ return null; }}
            String run() {{
                Object a = new Object() {{ class read {{}} int read({arg}) {{ return 1; }} }};
                return read();
            }}
        }}"
        );
        jump(&index(&source, &[]), &source, "read();", CALLER, 2);
    }
    let source = "class Base { String read(String s) { return s; } }
        class Use extends Base {
            int read(Object o) { return 1; }
            String run() {
                Object a = new Object() { class read {} };
                Object b = new Base() { class read {}
                    int read(Object o) { return 2; }
                    String get() { return read(\"inner\"); }
                };
                return read(\"outer\");
            }
        }";
    let idx = index(source, &[]);
    ranked_lines(&idx, source, "read(\"inner\")", &[1, 3, 7, 5, 6]);
    ranked_lines(&idx, source, "read(\"outer\")", &[1, 3, 5, 6]);
}

#[test]
fn switch_groups_cannot_expose_an_inherited_overload_as_a_direct_call() {
    let source = "class Base { String read(String s) { return s; } }
        class Use extends Base {
            int read(Object o) { return 1; }
            String run(int i) {
                switch (i) {
                    case 0: class read {} break;
                    case 1: class read {} break;
                    default: return read(\"ok\");
                }
                return null;
            }
        }";
    ranked_lines(&index(source, &[]), source, "read(\"ok\")", &[1, 3]);
}

#[test]
fn anonymous_types_cannot_expose_a_hidden_type_or_value_qualifier() {
    let source = "class Base { class Item {} String read; }
        class Item {}
        class Use extends Base {
            class read {}
            void run() {
                Object a = new Object() { class Item {} int read; };
                Object b = new Object() { class Item {} int read; };
                Item value = null;
                int n = read /* qualifier */.length();
            }
        }";
    let idx = index(source, &[]);
    ranked_lines(&idx, source, "Item value", &[1, 2, 6, 7]);
    ranked_lines(&idx, source, "read /* qualifier", &[1, 4]);
}

#[test]
fn an_uncertain_local_method_remains_a_candidate_without_a_global_namesake() {
    let source = "class Use { void run() {
        Object a = new Missing() {
            int read(Object o) { return 1; }
            int get() { return read(\"x\"); }
        };
    } }";
    let idx = index(source, &[]);
    for answer in answers(&idx, source, "read(\"x\")") {
        assert!(
            matches!(&answer, Answer::Matches { badge: Badge::BestMatches, targets, .. }
            if targets.len() == 1 && targets[0].span.line == 3),
            "{answer:?}"
        );
    }
}

#[test]
fn an_initializer_in_a_local_object_cannot_expose_enclosing_members() {
    let source = "class Base { String read; String load() { return read; } }
        class Use {
            int read;
            int load() { return 1; }
            void run() {
                Object a = new Base() {
                    { int read = 1, load = 2; }
                    String get() { return read + load(); }
                };
            }
        }";
    let idx = index(source, &[]);
    ranked_lines(&idx, source, "read +", &[1, 3]);
    ranked_lines(&idx, source, "load();", &[1, 4]);
}

#[test]
fn an_unrelated_parse_error_does_not_hide_a_same_body_local_value() {
    let source = "class Use {
        { int read = 0; }
        int get(int read) { return read; }
        void broken() { int n = ; }
    }";
    let idx = index(source, &[]);
    for answer in answers(&idx, source, "read; }") {
        assert!(
            matches!(&answer, Answer::Jump { target, .. }
            if target.kind == Some(Kind::Parameter) && target.span.line == 3),
            "{answer:?}"
        );
    }
}

#[test]
fn explicit_this_stays_in_its_own_body() {
    for (open, close) in [
        ("{", "}"),
        ("static {", "}"),
        ("void run() {", "}"),
        ("Use() {", "}"),
        ("Runnable task = () -> {", "};"),
        ("", ""),
    ] {
        let source = format!(
            "class Base {{ String text; String read() {{ return text; }} }}
            class Use {{
                int text;
                int read() {{ return text; }}
                {{ int read = 0, text = 0; }}
                {open}
                Object other = new Base() {{
                    String get() {{ return this.text.trim() + this.read(); }}
                }};
                {close}
                int own() {{ return this.read() + 1; }}
            }}"
        );
        let mut idx = index(&source, &[]);
        for partial in [false, true] {
            idx.incomplete = partial;
            ranked_lines(&idx, &source, "this.text", &[3, 1]);
            ranked_lines(&idx, &source, "this.read();", &[4, 1]);
            jump(&idx, &source, "this.read() +", CALLER, 4);
        }
    }
}

#[test]
fn explicit_this_keeps_local_anonymous_members_in_the_list() {
    let source = "class Use {
        int text;
        int read() { return 1; }
        { Object task = new Object() {
            String text;
            String read() { return text; }
            String get() { return this.text + this.read(); }
        }; }
    }";
    let idx = index(source, &[]);
    ranked_lines(&idx, source, "this.text", &[2, 5]);
    ranked_lines(&idx, source, "this.read", &[3, 6]);
}

#[test]
fn a_partial_index_checks_field_qualifiers_before_a_scoped_jump() {
    let source = "class Base { String text; }
        class Use {
            Integer text;
            void run() {
                Object first = new Object() { int text; };
                Object second = new Object() { int text; };
                Object last = new Base() {
                    int get() { return text /* inherited */.length(); }
                };
                text /* own */.intValue();
            }
        }";
    let mut idx = index(source, &[]);
    for partial in [false, true] {
        idx.incomplete = partial;
        ranked_lines(&idx, source, "text /* inherited", &[1, 3]);
        for answer in answers(&idx, source, "text /* own") {
            assert!(matches!(answer, Answer::Jump { target, .. } if target.span.line == 3));
        }
    }
}

#[test]
fn narrowed_types_need_known_bases_before_using_a_sibling() {
    for body in [
        "{ class Entry {} } static { class Entry {} } void run(Entry<String,String> e) {}",
        "void run(int i) { switch (i) {
            case 0: class Entry {} break;
            case 1: class Entry {} break;
            default: Entry<String,String> e = null;
        } }",
    ] {
        for base in ["java.util.Map<String,String>", "External"] {
            let source = format!(
                "class Entry<K,V> {{}}
                interface External extends java.util.Map<String,String> {{}}
                abstract class Use implements {base} {{ {body} }}"
            );
            ranked_lines(
                &index(&source, &[]),
                &source,
                "Entry<String,String> e",
                &[1],
            );
        }
        let source =
            format!("class Entry<K,V> {{}}\nclass Base {{}} class Use extends Base {{ {body} }}");
        for answer in answers(&index(&source, &[]), &source, "Entry<String,String> e") {
            assert!(matches!(answer, Answer::Jump { target, .. } if target.span.line == 1));
        }
    }
}

#[test]
fn a_local_type_in_the_current_initializer_shadows_an_external_member() {
    let source = "abstract class Use implements java.util.Map<String,String> {
        { class Entry {}
          Entry local = new Entry();
        }
    }";
    for answer in answers(&index(source, &[]), source, "Entry local") {
        assert!(matches!(answer, Answer::Jump { target, .. } if target.span.line == 2));
    }
}

#[test]
fn explicit_this_checks_a_newly_exposed_overload() {
    let source = "class Base { String read(String s) { return s; } }
        class Use extends Base {
            int read(Object o) { return 1; }
            { int read = 0; }
            String get() { return this.read(\"ok\"); }
        }";
    ranked_lines(&index(source, &[]), source, "this.read", &[3, 1]);
}

#[test]
fn normalized_packages_and_imports_do_not_override_hidden_types() {
    for (header, package) in [
        ("package lib . pkg;", "lib.pkg"),
        ("package /* comment */ lib.pkg;", "lib.pkg"),
        ("package lib.pkg;", "lib . pkg"),
        ("package app; import lib . pkg.Entry;", "lib.pkg"),
        ("package app; import lib . pkg.*;", "lib.pkg"),
    ] {
        let entry = format!("package {package};\npublic class Entry<K,V> {{}}");
        let files = [("lib/pkg/Entry.java", entry.as_str())];
        for (declaration, site) in [
            (
                "abstract class Use implements java.util.Map<String,String> { void get(Entry<String,String> item) {} }",
                "Entry<String",
            ),
            (
                "abstract class Use implements java.util.Map<String,String> { Object c = Entry /* key */.comparingByKey(); }",
                "Entry /* key */",
            ),
            ("class Use<Entry> { void get(Entry item) {} }", "Entry item"),
            (
                "class Use { <Entry> void get(Entry item) {} }",
                "Entry item",
            ),
        ] {
            let source = format!("{header}\n{declaration}");
            let mut idx = index(&source, &files);
            ranked_lines(&idx, &source, site, &[2]);
            idx.incomplete = true;
            for answer in answers(&idx, &source, site) {
                assert!(
                    matches!(&answer, Answer::Matches { badge: Badge::BestMatches, targets, truncated: false }
                    if targets.len() == 1 && targets[0].path == files[0].0 && targets[0].span.line == 2),
                    "{site}: {answer:?}"
                );
            }
        }
        let source = format!("{header}\nclass Use {{ Entry item; }}");
        for answer in answers(&index(&source, &files), &source, "Entry item") {
            assert!(matches!(answer, Answer::Jump { target, .. } if target.path == files[0].0));
        }
    }
}

#[test]
fn initializer_receivers_keep_anonymous_members_as_candidates() {
    for modifier in ["", "static"] {
        for (member, use_site, site) in [
            ("String read;", "String s = task.read;", "task.read"),
            (
                "String read() { return null; }",
                "task.read();",
                "task.read",
            ),
            (
                "String read() { return null; }",
                "java.util.function.Supplier<String> s = task::read;",
                "read;",
            ),
        ] {
            let source = format!(
                "class Use {{ {modifier} {{
                var task = new Object() {{ {member} }};
                {use_site}
            }} }}"
            );
            let mut idx = index(&source, &[]);
            for partial in [false, true] {
                idx.incomplete = partial;
                ranked_lines(&idx, &source, site, &[2]);
            }
        }
        let source = format!(
            "class Base {{ String read() {{ return null; }} }}
            class Use {{
                int read() {{ return 0; }}
                int read(int i) {{ return i; }}
                {modifier} {{
                    new Base() {{
                        String read() {{ return null; }}
                        String get() {{ return this.read(); }}
                    }}.read().trim();
                }}
            }}"
        );
        let mut idx = index(&source, &[]);
        for partial in [false, true] {
            idx.incomplete = partial;
            ranked_lines(&idx, &source, "}.read", &[1, 3, 4, 7]);
            ranked_lines(&idx, &source, "this.read", &[3, 4, 7, 1]);
        }
    }
}

#[test]
fn inherited_annotation_types_hide_normalized_imports() {
    for annotation in ["Entry", "Entry()"] {
        let source = format!(
            "package app; import lib . pkg.Entry;
             interface Base {{ @interface Entry {{}} }}
             class Use implements Base {{
                @{annotation} void run() {{}}
             }}"
        );
        let idx = index(
            &source,
            &[(
                "lib/pkg/Entry.java",
                "package lib.pkg; public @interface Entry {}",
            )],
        );
        ranked_lines(&idx, &source, &format!("{annotation} void"), &[2, 1]);
    }
}

#[test]
fn wildcard_imports_need_an_accessible_top_level_type() {
    for path in ["lib.pkg", "lib . pkg", "lib. /* gap */\npkg"] {
        let files = [(
            "lib/pkg/View.java",
            "package lib.pkg;
public class View {}",
        )];
        let source = format!("package app; import {path}.*; class Use {{ View item; }}");
        for answer in answers(&index(&source, &files), &source, "View item") {
            assert!(
                matches!(answer, Answer::Jump { badge: Badge::Resolved, target }
                if target.path == files[0].0 && target.span.line == 2)
            );
        }
        // A static wildcard names a type, not the similarly spelled package.
        let static_import = source.replace("import ", "import static ");
        ranked_lines(
            &index(&static_import, &files),
            &static_import,
            "View item",
            &[2],
        );

        for (other, name) in [
            ("", "String"),
            ("", "Internal"),
            ("import java.util.*;", "List"),
            ("import java.util.Map.*;", "Entry"),
        ] {
            let source = format!(
                "package app; import {path}.*; {other}
                class Use {{ void run({name} item) {{}} }}"
            );
            let helper = format!("package lib.pkg; public class Helper {{}}\nclass {name} {{}}");
            let mut idx = index(&source, &[("lib/pkg/Helper.java", &helper)]);
            let site = format!("{name} item");
            ranked_lines(&idx, &source, &site, &[2]);
            idx.incomplete = true;
            for answer in answers(&idx, &source, &site) {
                assert!(
                    matches!(answer, Answer::Matches { badge: Badge::BestMatches, targets, truncated: false }
                    if targets.len() == 1 && targets[0].span.line == 2)
                );
            }
        }
    }
}

#[test]
fn anonymous_members_rank_as_members_before_truncation() {
    for (member, body, site) in [
        (
            "int read;",
            "var task = new Object() { MEMBER }; int i = task.read;",
            "task.read",
        ),
        (
            "int read() { return 1; }",
            "var task = new Object() { MEMBER }; task.read();",
            "task.read",
        ),
        (
            "int read() { return 1; }",
            "var task = new Object() { MEMBER }; java.util.function.IntSupplier s = task::read;",
            "read;",
        ),
        (
            "int read() { return 1; }",
            "new Object() { MEMBER }.read();",
            "}.read",
        ),
    ] {
        let body = body.replace("MEMBER", member);
        let others = (0..64)
            .map(|i| format!("class Other{i} {{ {member} }}\n"))
            .collect::<String>();
        for modifier in ["", "static"] {
            let source = format!("class Use {{ {modifier} {{\n{body}\n}} }}");
            let mut idx = index(&source, &[("app/Other.java", &others)]);
            for partial in [false, true] {
                idx.incomplete = partial;
                let [link, lookup] = answers(&idx, &source, site);
                assert!(matches!(link, Answer::NameOnly));
                let Answer::Matches {
                    badge: Badge::BestMatches,
                    targets,
                    truncated: true,
                } = lookup
                else {
                    panic!("{site}: {lookup:?}");
                };
                assert_eq!(targets.len(), 64);
                assert_eq!(
                    (targets[0].path, targets[0].span.line),
                    (CALLER, 2),
                    "{site}"
                );
                for (i, target) in targets[1..].iter().enumerate() {
                    assert_eq!(
                        (target.path, target.span.line),
                        ("app/Other.java", i as u32 + 1)
                    );
                }
            }
        }
    }
}

#[test]
fn package_types_do_not_bind_java_values_or_annotation_elements() {
    for (header, owner) in [
        ("package app; import lib . pkg.*;", "lib.pkg"),
        ("package app; import lib. /* gap */ pkg.View;", "lib.pkg"),
        ("package lib . pkg;", "lib.pkg"),
        ("package lib.pkg;", "lib . pkg"),
        ("package app; import lib.pkg.View;", "lib . pkg"),
    ] {
        let other = format!("package {owner};\npublic class View {{}}");
        let package = header.split(';').next().unwrap();
        for same_file in [true, false] {
            let action = "enum Action { View, Edit }";
            let local = if same_file { action } else { "" };
            for arm in [
                "View -> 1; default -> 2;",
                "View: yield 1; default: yield 2;",
            ] {
                let source = format!(
                    "{header}\n\n{local}\nclass Use {{ int run(Action a) {{ return switch(a) {{ case {arm} }}; }} }}"
                );
                let mut idx = index(&source, &[("aaa/View.java", &other)]);
                if !same_file {
                    insert(
                        &mut idx,
                        "zzz/Action.java",
                        &format!("{package};\n\n{action}"),
                    );
                }
                for partial in [false, true] {
                    idx.incomplete = partial;
                    ranked_lines(&idx, &source, arm, &[3, 2]);
                }
            }
        }
        for (name, body, site) in [
            (
                "value",
                "@SuppressWarnings(value = \"unchecked\") void f() {}",
                "value =",
            ),
            (
                "MONDAY",
                "int f(java.time.DayOfWeek d) { switch(d) { case MONDAY: return 1; default: return 2; } }",
                "MONDAY:",
            ),
        ] {
            let header = header.replace("View", name);
            let source = format!("{header}\nclass Use {{ {body} }}");
            let other = other.replace("View", name);
            let mut idx = index(&source, &[(&format!("aaa/{name}.java"), &other)]);
            for partial in [false, true] {
                idx.incomplete = partial;
                ranked_lines(&idx, &source, site, &[2]);
            }
        }
    }
}

#[test]
fn wildcard_type_candidates_survive_the_result_limit() {
    for (extra, base, declaration) in [
        ("", "", "enum View { OK }"),
        ("", "", "record View(int i) {}"),
        ("import java.util.*;", "", "class View {}"),
        ("", "extends External", "class View {}"),
    ] {
        let source = format!(
            "package app; import views.*; {extra} class Use {base} {{ void accept(View item) {{}} }}"
        );
        let view = format!("package views;\npublic {declaration}");
        for count in [1, 64] {
            let others = (0..count)
                .map(|i| format!("class C{i} {{ static class View {{}} }}\n"))
                .collect::<String>();
            let mut idx = index(
                &source,
                &[("aaa/Other.java", &others), ("views/View.java", &view)],
            );
            let [link, lookup] = answers(&idx, &source, "View item");
            assert!(matches!(link, Answer::NameOnly));
            let Answer::Matches {
                badge: Badge::BestMatches,
                targets,
                truncated,
            } = lookup
            else {
                panic!("{lookup:?}")
            };
            assert_eq!(truncated, count == 64);
            assert_eq!(targets.len(), (count + 1).min(64));
            assert_eq!(targets[0].path, "views/View.java");
            for (i, target) in targets[1..].iter().enumerate() {
                assert_eq!(target.container, Some(format!("C{i}").as_str()));
            }
            idx.incomplete = true;
            for answer in answers(&idx, &source, "View item") {
                assert!(
                    matches!(answer, Answer::Matches { badge: Badge::BestMatches, targets, truncated: false }
                    if targets.len() == 1 && targets[0].path == "views/View.java")
                );
            }
        }
    }
}

#[test]
fn uncertain_type_lookup_preserves_package_and_import_precedence() {
    let nested = (0..64)
        .map(|i| format!("class C{i} {{ static class View {{}} }}\n"))
        .collect::<String>();
    for (header, path) in [
        ("package views; import other.*;", "views/View.java"),
        ("package other; import views.View;", "views/View.java"),
        ("package app; import views.*;", "views/View.java"),
    ] {
        let source = format!("{header} class Use extends External {{ View item; }}");
        let idx = index(
            &source,
            &[
                ("aaa/Other.java", &nested),
                ("other/View.java", "package other; public class View {}"),
                ("views/View.java", "package views; public class View {}"),
            ],
        );
        let [link, lookup] = answers(&idx, &source, "View item");
        assert!(matches!(link, Answer::NameOnly));
        assert!(
            matches!(lookup, Answer::Matches { badge: Badge::BestMatches, targets, truncated: true }
            if targets.len() == 64 && targets[0].path == path),
            "{header}"
        );
    }
}

#[test]
fn annotation_names_keep_their_type_binding_and_elements_keep_their_list() {
    let source = "package app; import api . tags.Note; import api . tags.value;
        @Note(value = 1) class Use {}";
    let idx = index(
        source,
        &[
            (
                "api/tags/Note.java",
                "package api.tags; public @interface Note { int value(); }",
            ),
            (
                "api/tags/value.java",
                "package api.tags; public class value {}",
            ),
        ],
    );
    for answer in answers(&idx, source, "Note(") {
        assert!(
            matches!(answer, Answer::Jump { target, .. } if target.path == "api/tags/Note.java")
        );
    }
    list(&idx, source, "value =");
}

#[test]
fn expression_qualifiers_keep_inherited_and_static_values() {
    for (header, base) in [
        ("import zzz . pkg.View;", " extends lib.Base"),
        ("import zzz . pkg.View;", " extends lib.Child"),
        ("import zzz . pkg.View; import static lib.Child.*;", ""),
        ("import zzz . pkg.View; import static lib . Base.View;", ""),
        ("import zzz. /* gap */ pkg.*;", " extends lib.Base"),
        ("import zzz . pkg.View; import static lib.Base.*;", ""),
        ("import zzz . pkg.View; import static lib.Base.View;", ""),
        ("import zzz.pkg.*; import static lib.Base.View;", ""),
        ("import zzz.pkg.*; import static lib.Base.*;", ""),
    ] {
        let source = format!(
            "package app; {header} class Use{base} {{
                void run() {{ View /* call */.draw(); Object a = View /* field */.x;
                    Runnable r = View /* ref */::draw; }}
            }}"
        );
        for count in [0, 63] {
            let others = (0..count)
                .map(|i| format!("class C{i} {{ Object View; }}\n"))
                .collect::<String>();
            let mut idx = index(
                &source,
                &[
                    ("aaa/Other.java", &others),
                    (
                        "lib/Child.java",
                        "package lib; public class Child extends Base {}",
                    ),
                    (
                        "lib/Base.java",
                        "package lib; public class Base {
                            public static Real View = new Real();
                            public static class Real { public Object x; public void draw() {} }
                        }",
                    ),
                    ("zzz/pkg/View.java", "package zzz.pkg; public class View {}"),
                ],
            );
            for partial in [false, true] {
                idx.incomplete = partial;
                for site in ["View /* call", "View /* field", "View /* ref"] {
                    let [link, lookup] = answers(&idx, &source, site);
                    assert!(
                        matches!(link, Answer::NameOnly),
                        "{header} {site}: {link:?}"
                    );
                    let Answer::Matches {
                        badge: Badge::BestMatches,
                        targets,
                        truncated,
                    } = lookup
                    else {
                        panic!("{lookup:?}")
                    };
                    assert_eq!(truncated, count == 63);
                    assert_eq!(targets.len(), (count + 2).min(64));
                    for (i, target) in targets[..count].iter().enumerate() {
                        assert_eq!(
                            (target.path, target.span.line),
                            ("aaa/Other.java", i as u32 + 1)
                        );
                    }
                    assert_eq!(
                        (targets[count].path, targets[count].kind),
                        ("lib/Base.java", Some(Kind::Field)),
                        "{header} {site}"
                    );
                    if count == 0 {
                        assert_eq!(targets[1].path, "zzz/pkg/View.java");
                    }
                }
            }
        }
    }
}

#[test]
fn a_possible_field_does_not_override_a_parameter_or_a_type_context() {
    let source = "package app; import zzz . pkg.View;
        class Use extends lib.Base {
            void run(View item, Object View) {
                View /* parameter */.toString();
                java.util.function.Supplier<?> s = View::new;
            }
        }";
    let mut idx = index(
        source,
        &[
            (
                "lib/Base.java",
                "package lib; public class Base { public static Object View; }",
            ),
            ("zzz/pkg/View.java", "package zzz.pkg; public class View {}"),
        ],
    );
    for site in ["View item", "View::new"] {
        for answer in answers(&idx, source, site) {
            assert!(matches!(answer, Answer::Jump { target, .. }
                if target.path == "zzz/pkg/View.java" && target.kind == Some(Kind::Type)));
        }
    }
    for partial in [false, true] {
        idx.incomplete = partial;
        for answer in answers(&idx, source, "View /* parameter") {
            assert!(
                matches!(answer, Answer::Jump { badge: Badge::Scoped, target }
                if target.path == CALLER && target.kind == Some(Kind::Parameter))
            );
        }
    }
}

#[test]
fn unrelated_fields_do_not_displace_a_type_qualifier() {
    let others = (0..64)
        .map(|i| format!("class C{i} {{ Object View; }}\n"))
        .collect::<String>();
    for (imports, base) in [
        ("", " extends Base"),
        ("import static app.Base.*;", ""),
        ("import static app.Base.other;", ""),
    ] {
        let source = format!(
            "package app; import zzz.View; {imports}
            class Use{base} {{ void run() {{ View /* type */.draw(); }} }}"
        );
        let idx = index(
            &source,
            &[
                ("aaa/Other.java", &others),
                (
                    "app/Base.java",
                    "package app; public class Base { public static int other; }",
                ),
                (
                    "zzz/View.java",
                    "package zzz; public class View { public static void draw() {} }",
                ),
            ],
        );
        for answer in answers(&idx, &source, "View /* type") {
            assert!(
                matches!(answer, Answer::Jump { target, .. } if target.path == "zzz/View.java"),
                "{imports} {base}"
            );
        }
    }
}

fn qualifier_index(source: &str, declaration: &str, count: usize) -> Index {
    let others = (0..count)
        .map(|i| format!("class C{i} {{ Object View; }}\n"))
        .collect::<String>();
    index(
        source,
        &[
            ("aaa/Other.java", &others),
            (
                "lib/Base.java",
                &format!("package lib; public {declaration}"),
            ),
            (
                "lib/Child.java",
                "package lib; public class Child extends Base {}",
            ),
            (
                "zzz/View.java",
                "package zzz; public class View { public static void draw() {} }",
            ),
        ],
    )
}

#[test]
fn a_static_import_cannot_supply_an_instance_field() {
    let instance = "class Base { public final Object other = null, View = null; }";
    for (import, declaration) in [
        ("lib.Base.*", instance),
        ("lib /* gap */ . Child . *", instance),
        ("java.util.Collections.*", instance),
        (
            "lib.Base.*",
            "class Base extends Parent { public Object View; }
                         class Parent { public static Object View; }",
        ),
    ] {
        let source = format!(
            "package app; import zzz.View; import static {import};
            class Use {{ void run() {{ View /* call */.draw(); }} }}"
        );
        for count in [0, 63, 64] {
            let mut idx = qualifier_index(&source, declaration, count);
            for partial in [false, true] {
                idx.incomplete = partial;
                for answer in answers(&idx, &source, "View /* call") {
                    if partial {
                        assert!(
                            matches!(&answer, Answer::Matches { badge: Badge::BestMatches, targets, truncated: false }
                            if targets.len() == 1 && targets[0].path == "zzz/View.java"),
                            "{import}: {answer:?}"
                        );
                    } else {
                        assert!(
                            matches!(&answer, Answer::Jump { badge: Badge::Resolved, target }
                            if target.path == "zzz/View.java"),
                            "{import}: {answer:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn an_unknown_owner_keeps_the_explicit_type_and_possible_field_at_the_limit() {
    for (import, base, modifier) in [
        ("", " extends java.util.ArrayList<String>", ""),
        ("import static missing.Owner.*;", "", "static"),
    ] {
        let source = format!(
            "package app; import zzz . pkg.View; {import}
            class Use{base} {{ void run() {{ View /* call */.draw(); }} }}"
        );
        let others = (0..64)
            .map(|i| format!("class C{i} {{ Object View; }}\n"))
            .collect::<String>();
        let possible =
            format!("package lib; public class Base {{ public {modifier} Object View; }}");
        let mut idx = index(
            &source,
            &[
                ("aaa/Other.java", &others),
                ("lib/Base.java", &possible),
                ("zzz/pkg/View.java", "package zzz.pkg; public class View {}"),
            ],
        );
        for partial in [false, true] {
            idx.incomplete = partial;
            let [link, lookup] = answers(&idx, &source, "View /* call");
            assert!(matches!(link, Answer::NameOnly));
            let Answer::Matches {
                targets,
                truncated: true,
                ..
            } = lookup
            else {
                panic!("{lookup:?}")
            };
            assert_eq!(targets.len(), 64);
            assert!(targets.iter().any(|t| t.path == "zzz/pkg/View.java"));
            if modifier == "static" {
                assert!(targets.iter().any(|t| t.path == "lib/Base.java"));
            }
        }
    }
}

#[test]
fn inherited_instance_fields_and_implicit_static_constants_still_hide_types() {
    for (header, base, declaration) in [
        (
            "",
            " extends lib.Base",
            "class Base { public Object View; }",
        ),
        (
            "import static lib.Base.*;",
            "",
            "interface Base { Object View = null; }",
        ),
        (
            "import static lib . Base . View;",
            "",
            "class Base { public /* gap */ static\n Object other, View; }",
        ),
    ] {
        let source = format!(
            "package app; import zzz.View; {header}
            class Use{base} {{ void run() {{ View /* call */.draw(); }} }}"
        );
        let mut idx = qualifier_index(&source, declaration, 63);
        for partial in [false, true] {
            idx.incomplete = partial;
            let [link, lookup] = answers(&idx, &source, "View /* call");
            assert!(matches!(link, Answer::NameOnly), "{declaration}: {link:?}");
            let Answer::Matches {
                targets,
                truncated: true,
                ..
            } = lookup
            else {
                panic!("{lookup:?}")
            };
            assert_eq!(targets.len(), 64);
            assert_eq!(targets[63].path, "lib/Base.java", "{declaration}");
        }
    }
}

#[test]
fn inaccessible_fields_hide_base_fields_without_hiding_imported_types() {
    for (header, base, access) in [
        ("import static lib.Base.*;", "", "private"),
        ("import static lib.Base.*;", "", "protected"),
        ("import static lib.Base.*;", "", ""),
        ("", " extends lib.Base", "private"),
        ("", " extends lib.Base", ""),
    ] {
        let source = format!(
            "package app; import zzz.View; {header}
            class Use{base} {{ void run() {{ View /* type */.draw(); }} }}"
        );
        let declaration = format!(
            "class Base extends Parent {{ {access} static Object View; }}
            class Parent {{ public static Object View; }}"
        );
        for count in [0, 63, 65] {
            let mut idx = qualifier_index(&source, &declaration, count);
            for partial in [false, true] {
                idx.incomplete = partial;
                for answer in answers(&idx, &source, "View /* type") {
                    if partial {
                        assert!(
                            matches!(answer, Answer::Matches { targets, truncated: false, .. }
                            if targets.len() == 1 && targets[0].path == "zzz/View.java")
                        );
                    } else {
                        assert!(
                            matches!(answer, Answer::Jump { target, .. } if target.path == "zzz/View.java")
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_field_from_the_named_owner_survives_the_cutoff_in_rank_order() {
    for (header, base, owner, access) in [
        (
            "import static lib.Outer.Base.*;",
            "",
            "Outer.Base",
            "public",
        ),
        ("", " extends lib.Outer.Base", "Outer.Base", "protected"),
        (
            "import lib.Outer;",
            " extends Outer.Base",
            "Outer.Base",
            "public",
        ),
        (
            "import lib.Outer.Base;",
            " extends Base",
            "Outer.Base",
            "public",
        ),
        ("import static lib.Base.View;", "", "Base", "public"),
        ("", " extends lib.Base", "Base", "protected"),
        (
            "import lib.Outer.*; import java.util.*;",
            " extends Base",
            "Outer.Base",
            "public",
        ),
    ] {
        let source = format!(
            "package app; import zzz . pkg.View; {header}
            class Use{base} {{ void run() {{ View /* field */.draw(); }} }}"
        );
        let class = format!("class Base {{ {access} static Object View; }}");
        let declaration = if owner == "Base" {
            format!("package lib; public {class}")
        } else {
            format!("package lib; public class Outer {{ public static {class} }}")
        };
        for count in [1, 62, 63, 64, 70] {
            let others = (0..count)
                .map(|i| format!("class C{i} {{ public static Object View; }}\n"))
                .collect::<String>();
            for path in ["aaa/Other.java", "yyy/Other.java"] {
                let mut idx = index(
                    &source,
                    &[
                        (path, &others),
                        ("lib/Owner.java", &declaration),
                        ("zzz/pkg/View.java", "package zzz.pkg; public class View {}"),
                    ],
                );
                for partial in [false, true] {
                    idx.incomplete = partial;
                    let [link, lookup] = answers(&idx, &source, "View /* field");
                    assert!(matches!(link, Answer::NameOnly));
                    let Answer::Matches {
                        targets, truncated, ..
                    } = lookup
                    else {
                        panic!("{lookup:?}")
                    };
                    assert_eq!(truncated, count + 2 > 64);
                    let mut expected = (1..=count.min(63))
                        .map(|line| (path, line))
                        .collect::<Vec<_>>();
                    expected.insert(
                        if path.starts_with('a') {
                            expected.len()
                        } else {
                            0
                        },
                        ("lib/Owner.java", 1),
                    );
                    if count < 63 {
                        expected.push(("zzz/pkg/View.java", 1));
                    }
                    assert_eq!(
                        targets
                            .iter()
                            .map(|t| (t.path, t.span.line))
                            .collect::<Vec<_>>(),
                        expected,
                        "{header} {base} {count} {path}"
                    );
                }
            }
        }
    }
}

#[test]
fn an_inherited_single_static_import_stays_ahead_of_wildcard_types() {
    let source = "package app; import zzz.pkg.*; import static lib.Child.View;
        class Use { void run() { View /* field */.draw(); } }";
    let others = (0..63)
        .map(|i| format!("class C{i} {{ public static Object View; }}\n"))
        .collect::<String>();
    for child in [
        "package lib; public enum Child implements Base { ONE }",
        "package lib; public record Child() implements Base {}",
        "package lib; public class Child implements lib /* base */ . Base {}",
        "package lib; import java.lang.annotation.*; @Target(ElementType.TYPE_USE) @interface Tag {} public class Child implements @Tag Base {}",
    ] {
        let mut idx = index(
            source,
            &[
                ("aaa/Other.java", &others),
                (
                    "lib/Base.java",
                    "package lib; public interface Base { Real View = new Real(); class Real { public void draw() {} } }",
                ),
                ("lib/Child.java", child),
                ("zzz/pkg/View.java", "package zzz.pkg; public class View {}"),
            ],
        );
        for partial in [false, true] {
            idx.incomplete = partial;
            let [link, lookup] = answers(&idx, source, "View /* field");
            assert!(matches!(link, Answer::NameOnly), "{child}: {link:?}");
            let Answer::Matches {
                targets, truncated, ..
            } = lookup
            else {
                panic!("{child}: {lookup:?}")
            };
            assert!(truncated);
            assert_eq!(targets.len(), 64);
            assert!(
                targets.iter().any(|t| t.path == "lib/Base.java"),
                "{child}: {targets:?}"
            );
        }
    }
}

#[test]
fn an_unknown_owner_preserves_wildcard_type_evidence_without_a_jump() {
    for (header, base) in [
        ("", " extends java.util.ArrayList<String>"),
        ("import static java.util.Collections.*;", ""),
    ] {
        let source = format!(
            "package app; import zzz.*; {header}
            class Use{base} {{ void run() {{ View /* type */.draw(); }} }}"
        );
        for count in [1, 63, 64, 70] {
            let others = (0..count)
                .map(|i| format!("class C{i} {{ public static Object View; }}\n"))
                .collect::<String>();
            let mut idx = index(
                &source,
                &[
                    ("aaa/Other.java", &others),
                    ("zzz/View.java", "package zzz; public class View {}"),
                ],
            );
            for partial in [false, true] {
                idx.incomplete = partial;
                let [link, lookup] = answers(&idx, &source, "View /* type");
                assert!(matches!(link, Answer::NameOnly));
                let Answer::Matches {
                    targets, truncated, ..
                } = lookup
                else {
                    panic!("{lookup:?}")
                };
                assert_eq!(targets[0].path, "zzz/View.java");
                assert_eq!(truncated, count >= 64);
                assert_eq!(
                    targets[1..].iter().map(|t| t.span.line).collect::<Vec<_>>(),
                    (1..=count.min(63)).collect::<Vec<_>>()
                );
            }
        }
    }
}

#[test]
fn unrelated_anonymous_objects_do_not_compete_with_a_factory_result() {
    for count in [1, 64, 70] {
        let noise = "new Object() { void render() {} };\n".repeat(count);
        let source = format!(
            "package app; import api.View; class Use {{
            View factory() {{ return new View(); }}
            void run() {{ var v = factory(); v.render(); Runnable r = v::render; {noise} }}
            void other() {{ var v = new Object() {{ void render() {{}} }}; {noise} }}
        }}"
        );
        let mut idx = index(
            &source,
            &[(
                "api/View.java",
                "package api; public class View { public void render() {} }",
            )],
        );
        for partial in [false, true] {
            idx.incomplete = partial;
            for site in ["v.render", "render;"] {
                let [link, lookup] = answers(&idx, &source, site);
                assert!(matches!(link, Answer::NameOnly));
                assert!(
                    matches!(lookup, Answer::Matches { targets, truncated: false, .. }
                        if targets.len() == 1 && targets[0].path == "api/View.java")
                );
            }
        }
    }
}

#[test]
fn a_wildcard_cannot_evict_a_field_from_a_qualified_base() {
    for base in ["lib.Base", "lib.Outer.Base"] {
        let source = format!(
            "package app; import zzz.*;
            class Use extends {base} {{ void run() {{ View /* field */.draw(); }} }}"
        );
        let declaration = if base == "lib.Base" {
            "class Base { public Object View; }"
        } else {
            "class Outer { public static class Base { public Object View; } }"
        };
        let mut idx = qualifier_index(&source, declaration, 63);
        for partial in [false, true] {
            idx.incomplete = partial;
            let [link, lookup] = answers(&idx, &source, "View /* field");
            assert!(matches!(link, Answer::NameOnly));
            let Answer::Matches { targets, .. } = lookup else {
                panic!("{lookup:?}")
            };
            assert_eq!(targets[63].path, "lib/Base.java");
        }
    }
}

#[test]
fn retaining_two_possible_readings_keeps_their_relative_order() {
    let source = "package app; import zzz . pkg.View; import static missing.Owner.*;
        class Use { void run() { View /* call */.draw(); } }";
    for count in [63, 64] {
        let noise = (0..count)
            .map(|i| format!("class C{i} {{ Object View; }}\n"))
            .collect::<String>();
        let mut idx = index(
            source,
            &[
                ("aaa/Other.java", &noise),
                (
                    "lib/Base.java",
                    "package lib; public class Base { public static Object View; }",
                ),
                ("zzz/pkg/View.java", "package zzz.pkg; public class View {}"),
            ],
        );
        for partial in [false, true] {
            idx.incomplete = partial;
            let [link, lookup] = answers(&idx, source, "View /* call");
            assert!(matches!(link, Answer::NameOnly));
            let Answer::Matches { targets, .. } = lookup else {
                panic!("{lookup:?}")
            };
            assert_eq!(targets[62].path, "lib/Base.java");
            assert_eq!(targets[63].path, "zzz/pkg/View.java");
        }
    }
}

#[test]
fn an_unresolved_owner_does_not_cost_the_field_at_the_cutoff() {
    for (header, base, declaration) in [
        (
            "import lib.*;",
            " extends Base",
            "class Base { public static Object View; }",
        ),
        (
            "import lib.Outer.*;",
            " extends Base",
            "class Outer { public static class Base { public static Object View; } }",
        ),
        (
            "import static lib.Outer.Base.*;",
            "",
            "interface Outer { class Base { public static Object View; } }",
        ),
        (
            "import static lib.Outer.Base.*;",
            "",
            "record Outer() { public static class Base { public static Object View; } }",
        ),
        (
            "",
            " extends lib . Base",
            "class Base { public static Object View; }",
        ),
    ] {
        let source = format!(
            "package app; import zzz . pkg.View; {header}
            class Use{base} {{ void run() {{ View /* field */.draw(); }} }}"
        );
        let noise = (0..63)
            .map(|i| format!("class C{i} {{ public static Object View; }}\n"))
            .collect::<String>();
        let mut idx = index(
            &source,
            &[
                ("aaa/Other.java", &noise),
                (
                    "lib/Owner.java",
                    &format!("package lib; public {declaration}"),
                ),
                ("zzz/pkg/View.java", "package zzz.pkg; public class View {}"),
            ],
        );
        for partial in [false, true] {
            idx.incomplete = partial;
            let [link, lookup] = answers(&idx, &source, "View /* field");
            assert!(matches!(link, Answer::NameOnly));
            let Answer::Matches { targets, .. } = lookup else {
                panic!("{lookup:?}")
            };
            assert!(
                targets.iter().any(|t| t.path == "lib/Owner.java"),
                "{header} {base} {declaration} {partial}"
            );
        }
    }
}

#[test]
fn lower_priority_imports_do_not_replace_possible_inherited_fields() {
    for (header, base, child) in [
        (
            "import static zzz.More.*; import static lib.Child.View;",
            "",
            "enum Child implements Base { ONE }",
        ),
        (
            "import static lib.Child.View; import static zzz.More.*;",
            "",
            "class Child implements Base {}",
        ),
        (
            "import static lib.Child.View; import static zzz.More.*;",
            "",
            "class Child implements lib /* gap */ . Base {}",
        ),
        (
            "import static zzz.More.View;",
            " implements lib . Base",
            "class Child {}",
        ),
        (
            "import static zzz.More.View;",
            " implements lib.Base",
            "class Child {}",
        ),
        (
            "import static zzz.More.*;",
            " implements lib.Child",
            "interface Child extends lib . Base {}",
        ),
        (
            "import zzz . pkg.View; import static lib.Child.View;",
            "",
            "enum Child implements Base { ONE }",
        ),
        (
            "import zzz . pkg.View; import static lib.Child.*;",
            "",
            "record Child() implements Base {}",
        ),
        (
            "import zzz . pkg.View; import static lib.Child.View;",
            "",
            "class Child implements Base {}",
        ),
        (
            "import zzz . pkg.View; import static lib.Child.View;",
            "",
            "class Child implements lib . Base {}",
        ),
    ] {
        let (other, declaration) = if header.contains("pkg") {
            ("zzz/pkg/View.java", "package zzz.pkg; public class View {}")
        } else {
            (
                "zzz/More.java",
                "package zzz; public class More { public static Object View; }",
            )
        };
        check_inherited_cutoff(
            &format!("{header} class Use{base}"),
            "",
            ("lib/Child.java", &format!("package lib; public {child}")),
            (other, declaration),
        );
    }
}

#[test]
fn unresolved_inner_bases_precede_enclosing_fields() {
    for (imports, base) in [
        ("", "lib . Base"),
        ("import lib.*; import java.util.*;", "Base"),
        ("", "lib.Base"),
        ("", "lib.Child"),
    ] {
        for outer in ["zzz.More", "zzz . More"] {
            check_inherited_cutoff(
                &format!("{imports} class Use extends {outer} {{ class Inner implements {base}"),
                "}",
                (
                    "lib/Child.java",
                    "package lib; public interface Child extends lib . Base {}",
                ),
                (
                    "zzz/More.java",
                    "package zzz; public class More { public static Object View; }",
                ),
            );
        }
    }
}

#[test]
fn a_written_owner_does_not_match_a_different_enclosing_class() {
    for (imports, base) in [
        ("", "lib . Base"),
        ("import lib.*; import java.util.*;", "Base"),
        ("", "lib.Base"),
    ] {
        for member in ["View", "*"] {
            for (path, file, child) in [
                (
                    "Child",
                    "lib/Child.java",
                    format!("class Child implements {base} {{}}"),
                ),
                (
                    "Parent.Child",
                    "lib/Parent.java",
                    format!("class Parent {{ public static class Child implements {base} {{}} }}"),
                ),
            ] {
                check_inherited_cutoff(
                    &format!("import static lib.{path}.{member}; class Use"),
                    "",
                    (file, &format!("package lib; {imports} public {child}")),
                    (
                        "lib/Z.java",
                        "package lib; class Z { public static class Child { public static Object View; } }",
                    ),
                );
            }
        }
    }
}

const CHILD: (&str, &str) = (
    "zzz/Child.java",
    "package zzz; public class Child { public static Object View; }",
);
const BOX_CHILD: (&str, &str) = (
    "zzz/Box.java",
    "package zzz; public class Box { public static class Child { public static Object View; } }",
);

#[test]
fn a_shadowed_base_name_cannot_reserve_an_inherited_field_slot() {
    let imports = "import lib.*; import java.util.*;";
    let child = "class Child implements Base {}";
    let member = "class Box { public static class Child implements Base {} }";
    for (wildcard, decoy) in [
        ("import zzz.*;", CHILD),
        ("import static zzz.Box.*;", BOX_CHILD),
    ] {
        for (header, base, path, declaration) in [
            ("import pkg.Child;", "Child", "pkg/Child.java", child),
            ("", "Child", "app/Child.java", child),
            // CR-only lines leave the sibling's name known but its bases opaque.
            (
                "",
                "Child",
                "app/Child.java",
                "class Child // note\rimplements Base {}",
            ),
            ("import pkg.Box.Child;", "Child", "pkg/Box.java", member),
            (
                "import static pkg.Box.Child;",
                "Child",
                "pkg/Box.java",
                member,
            ),
            ("import pkg.Box;", "Box.Child", "pkg/Box.java", member),
            ("", "pkg.Child", "pkg/Child.java", child),
            (
                "import pkg.Child;",
                "Child",
                "pkg/Child.java",
                "class Child implements lib . Base {}",
            ),
        ] {
            let package = path.split_once('/').unwrap().0;
            check_inherited_cutoff(
                &format!("{header} {wildcard} class Use extends {base}"),
                "",
                (
                    path,
                    &format!("package {package}; {imports} public {declaration}"),
                ),
                decoy,
            );
        }
    }
    check_inherited_cutoff(
        "import pkg.*; import zzz.*; class Use extends Child",
        "",
        (
            "pkg/Child.java",
            &format!("package pkg; {imports} public {child}"),
        ),
        (
            "zzz/Child.java",
            "package zzz; class Child { public static Object View; }",
        ),
    );
}

#[test]
fn a_member_class_hides_imported_bases_and_package_prefixes() {
    let imports = "import lib.*; import java.util.*;";
    for (import, decoy) in [("zzz.Child", CHILD), ("zzz.Box.Child", BOX_CHILD)] {
        for (outer, parent) in [
            ("{ static class Child implements Base {}", "class Parent {}"),
            (
                "extends pkg.Parent {",
                "class Parent { public static class Child implements Base {} }",
            ),
        ] {
            check_inherited_cutoff(
                &format!(
                    "import {import}; {imports} class Outer {outer} static class Use extends Child"
                ),
                "}",
                (
                    "pkg/Parent.java",
                    &format!("package pkg; {imports} public {parent}"),
                ),
                decoy,
            );
        }
    }
    for header in ["import pkg.zzz;", "import pkg.*;"] {
        check_inherited_cutoff(
            &format!("{header} class Use extends zzz.Child"),
            "",
            (
                "pkg/zzz.java",
                "package pkg; import lib.*; import java.util.*; public class zzz { public static class Child implements Base {} }",
            ),
            CHILD,
        );
    }
}

#[test]
fn wildcard_member_types_respect_visibility_at_the_cutoff() {
    for prefix in ["import", "import static"] {
        for outer in [
            "class Box { public static class zzz",
            "interface Box { class zzz",
        ] {
            check_inherited_cutoff(
                &format!("{prefix} pkg.Box.*; class Use extends zzz.Child"),
                "",
                (
                    "pkg/Box.java",
                    &format!(
                        "package pkg; import lib.*; import java.util.*; public {outer} {{ public static class Child implements Base {{}} }} }}"
                    ),
                ),
                CHILD,
            );
        }
        check_inherited_cutoff(
            &format!("import pkg.*; {prefix} zzz.Box.*; class Use extends Child"),
            "",
            (
                "pkg/Child.java",
                "package pkg; import lib.*; import java.util.*; public class Child implements Base {}",
            ),
            (
                "zzz/Box.java",
                "package zzz; public class Box { static class Child { public static Object View; } }",
            ),
        );
    }
}

#[test]
fn static_imports_cannot_supply_an_inner_class_as_a_base() {
    for member in ["*", "Child"] {
        for base in ["implements lib.Base", "implements Base"] {
            check_inherited_cutoff(
                &format!("import pkg.*; import static zzz.Box.{member}; class Use extends Child"),
                "",
                (
                    "pkg/Child.java",
                    &format!(
                        "package pkg; import lib.*; import java.util.*; public class Child {base} {{}}"
                    ),
                ),
                (
                    "zzz/Box.java",
                    "package zzz; public class Box { public static void Child() {} public class Child { public Object View; } }",
                ),
            );
        }
    }
}

#[test]
fn implicit_interface_members_can_qualify_static_imports() {
    for member in ["*", "Child"] {
        for owner in ["Box", "Container.Box"] {
            let declaration = if owner == "Box" {
                "class Box { public static void Child() {} public class Child { public Object View; } }"
            } else {
                "interface Container { class Box { public static void Child() {} public class Child { public Object View; } } }"
            };
            check_inherited_cutoff(
                &format!(
                    "import pkg.*; import static zzz.Holder.{owner}.{member}; class Use extends Child"
                ),
                "",
                (
                    "pkg/Child.java",
                    "package pkg; public class Child implements lib.Base {}",
                ),
                (
                    "zzz/Holder.java",
                    &format!("package zzz; public interface Holder {{ {declaration} }}"),
                ),
            );
        }
    }
}

#[test]
fn same_package_imports_cannot_supply_a_private_member_type() {
    let noise = (0..63)
        .map(|i| format!("class C{i} {{ public static Object View; }}\n"))
        .collect::<String>();
    for import in ["static app.Box.Child", "static app.Box.*", "app.Box.*"] {
        let source = format!(
            "package app; import pkg.*; import {import}; class Use extends Child {{
                void run() {{ View /* call */.draw(); int x = View /* read */.x; Runnable r = View::draw; }}
            }}"
        );
        let mut idx = index(
            &source,
            &[
                ("app/A.java", &format!("package app; {noise}")),
                (
                    "app/Base.java",
                    "package app; public interface Base { Real View = new Real(); class Real { public int x; public void draw() {} } }",
                ),
                (
                    "pkg/Child.java",
                    "package pkg; public class Child implements app.Base {}",
                ),
                (
                    "app/Box.java",
                    "package app; public class Box { public static void Child() {} private static class Child { public Object View; } }",
                ),
            ],
        );
        for partial in [false, true] {
            idx.incomplete = partial;
            for site in ["View /* call", "View /* read", "View::draw"] {
                let [link, lookup] = answers(&idx, &source, site);
                assert!(matches!(link, Answer::NameOnly));
                let Answer::Matches {
                    targets, truncated, ..
                } = lookup
                else {
                    panic!("{lookup:?}");
                };
                assert!(truncated);
                assert_eq!(
                    targets[63].path, "app/Base.java",
                    "{import} {partial} {site}"
                );
            }
        }
    }
}

#[test]
fn importable_member_bases_keep_their_fields_at_the_cutoff() {
    for member in ["*", "Child"] {
        for (prefix, outer, child, constructor) in [
            (
                "import",
                "class",
                "public class",
                "Use(zzz.Box b) { b.super(); }",
            ),
            ("import static", "class", "public static class", ""),
            ("import static", "interface", "class", ""),
            ("import static", "class", "public interface", ""),
        ] {
            let base = if child.ends_with("interface") {
                "implements"
            } else {
                "extends"
            };
            let source = format!(
                "package app; {prefix} zzz.Box.{member}; class Use {base} Child {{
                    {constructor} void run() {{ View.run(); }}
                }}"
            );
            let declaration = format!(
                "package zzz; public {outer} Box {{ {child} Child {{
                    public static final Runnable View = () -> {{}};
                }} }}"
            );
            check_base_field(&source, &[("zzz/Box.java", &declaration)], "zzz/Box.java");
        }
    }
}

#[test]
fn a_static_method_import_leaves_a_package_or_wildcard_base_available() {
    for (imports, name, base) in [
        ("import zzz.*;", "Child", "Child"),
        ("", "zzz", "zzz.Child"),
    ] {
        let source = format!(
            "package app; {imports} import static pkg.Box.{name}; class Use extends {base} {{
                void run() {{ View.run(); }}
            }}"
        );
        let decoy = format!(
            "package pkg; public class Box {{ public static void {name}() {{}} public class {name} {{}} }}"
        );
        check_base_field(
            &source,
            &[
                ("pkg/Box.java", &decoy),
                (
                    "zzz/Child.java",
                    "package zzz; public class Child { public Runnable View; }",
                ),
            ],
            "zzz/Child.java",
        );
    }
}

fn check_base_field(source: &str, files: &[(&str, &str)], expected: &str) {
    let noise = (0..64)
        .map(|i| format!("class C{i} {{ public static Object View; }}\n"))
        .collect::<String>();
    let mut idx = index(source, files);
    insert(&mut idx, "aaa/Other.java", &noise);
    for partial in [false, true] {
        idx.incomplete = partial;
        let [link, lookup] = answers(&idx, source, "View");
        assert!(matches!(link, Answer::NameOnly));
        assert!(
            matches!(lookup, Answer::Matches { badge: Badge::BestMatches, targets, truncated: true }
            if targets.len() == 64 && targets[63].path == expected),
            "{source} {files:?} {partial}"
        );
    }
}

fn check_inherited_cutoff(
    header: &str,
    end: &str,
    child: (&str, &str),
    (other, declaration): (&str, &str),
) {
    let source = format!(
        "package app; {header} {{ void run() {{
        View /* call */.draw();
        int x = View /* read */.x;
        Runnable r = View /* reference */::draw;
    }} }} {end}"
    );
    for count in [1, 62, 63] {
        let noise = (0..count)
            .map(|i| format!("class C{i} {{ public static Object View; }}\n"))
            .collect::<String>();
        let mut idx = index(
            &source,
            &[
                ("aaa/Other.java", &noise),
                (
                    "lib/Base.java",
                    "package lib; public interface Base { Real View = new Real(); class Real { public int x; public void draw() {} } }",
                ),
                child,
                (other, declaration),
            ],
        );
        let mut expected = (1..=count)
            .map(|line| ("aaa/Other.java", line))
            .collect::<Vec<_>>();
        expected.push(("lib/Base.java", 1));
        if count < 63 {
            expected.push((other, 1));
        }
        for partial in [false, true] {
            idx.incomplete = partial;
            for site in ["View /* call", "View /* read", "View /* reference"] {
                let [link, lookup] = answers(&idx, &source, site);
                assert!(matches!(link, Answer::NameOnly));
                let Answer::Matches {
                    badge: Badge::BestMatches,
                    targets,
                    truncated,
                } = lookup
                else {
                    panic!("{lookup:?}")
                };
                assert_eq!(truncated, count == 63);
                assert_eq!(
                    targets
                        .iter()
                        .map(|t| (t.path, t.span.line))
                        .collect::<Vec<_>>(),
                    expected,
                    "{header} {child:?} {partial} {site}"
                );
            }
        }
    }
}

#[test]
fn a_static_method_import_does_not_hide_the_type_or_a_wildcard_field() {
    let noise = (0..64)
        .map(|i| format!("class C{i} {{ public static Object View; }}\n"))
        .collect::<String>();
    for owner in ["class Child {", "enum Child { ONE;", "record Child() {"] {
        for (header, path, declaration) in [
            (
                "import zzz . pkg.View;",
                "zzz/pkg/View.java",
                "package zzz.pkg; public class View { public static void draw() {} }",
            ),
            (
                "import static zzz.More.*;",
                "zzz/More.java",
                "package zzz; public class More { public static Real View; public static class Real { public void draw() {} } }",
            ),
        ] {
            let source = format!(
                "package app; {header} import static lib.Child.View;
                class Use {{ void run() {{ View /* call */.draw(); }} }}"
            );
            let mut idx = index(
                &source,
                &[
                    ("aaa/Other.java", &noise),
                    (
                        "lib/Child.java",
                        &format!("package lib; public {owner} public static void View() {{}} }}"),
                    ),
                    (path, declaration),
                ],
            );
            for partial in [false, true] {
                idx.incomplete = partial;
                let [link, lookup] = answers(&idx, &source, "View /* call");
                if header.contains("static") {
                    assert!(matches!(link, Answer::NameOnly));
                    assert!(
                        matches!(lookup, Answer::Matches { targets, truncated: true, .. }
                        if targets.len() == 64 && targets[63].path == path
                        && targets[..63].iter().enumerate().all(|(i,t)| t.path == "aaa/Other.java" && t.span.line == i as u32 + 1))
                    );
                } else {
                    for answer in [link, lookup] {
                        assert!(
                            matches!(&answer, Answer::Matches { targets, truncated: false, .. }
                            if targets.len() == 1 && targets[0].path == path),
                            "{owner} {partial}: {answer:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_record_component_hides_an_interface_field_from_static_imports() {
    let source = "package app; import zzz . pkg.View; import static lib.Child.*;
        class Use { void run() { View /* call */.draw(); } }";
    let noise = (0..63)
        .map(|i| format!("class C{i} {{ public static Object View; }}\n"))
        .collect::<String>();
    for component in ["String View", "String... View"] {
        let mut idx = index(
            source,
            &[
                ("aaa/Other.java", &noise),
                (
                    "lib/Base.java",
                    "package lib; public interface Base { Object View = null; }",
                ),
                (
                    "lib/Child.java",
                    &format!("package lib; public record Child({component}) implements Base {{}}"),
                ),
                (
                    "zzz/pkg/View.java",
                    "package zzz.pkg; public class View { public static void draw() {} }",
                ),
            ],
        );
        for partial in [false, true] {
            idx.incomplete = partial;
            for answer in answers(&idx, source, "View /* call") {
                assert!(
                    match &answer {
                        Answer::Jump { target, .. } => target.path == "zzz/pkg/View.java",
                        Answer::Matches {
                            targets,
                            truncated: false,
                            ..
                        } => targets.len() == 1 && targets[0].path == "zzz/pkg/View.java",
                        _ => false,
                    },
                    "{component} {partial}: {answer:?}"
                );
            }
        }
    }
}
