//! A declared Java method is ready with the file. A spelling match still
//! needs an explicit lookup, even when it has only one candidate.
use rvw_intelligence::{
    Grammar,
    navigation::{Answer, Badge, Index, Kind},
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
    let start = source.find(site).unwrap() + site.rfind('.').unwrap() + 1;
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
                ..
            }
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
    jump(&imported, source, "local.render", "app/View.java", 2);
    jump(&imported, source, "qualified.render", "other/View.java", 1);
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
