use rvw_intelligence::{
    Grammar,
    navigation::{Answer, Index},
};
use std::time::{Duration, Instant};

fn index(path: &str, src: &str) -> Index {
    with_files(&[(path, src), ("dep.py", "def ping(): pass")])
}

fn with_files(files: &[(&str, &str)]) -> Index {
    let mut index = Index::default();
    for &(file, source) in files {
        let symbols = Grammar::detect(file, "")
            .unwrap()
            .symbols(source, Instant::now() + Duration::from_secs(5))
            .unwrap();
        index.insert(file.into(), symbols.into(), false);
    }
    index
}

fn jumps(path: &str, marked: &str, expected: &[(&str, u32)]) {
    let index = index(path, &marked.replace('§', ""));
    let mut expected = expected.iter();
    for (line, row) in marked.lines().enumerate() {
        let mut col = 1;
        for ch in row.chars() {
            if ch != '§' {
                col += 1;
                continue;
            }
            let answer = index.lookup(path, line as u32 + 1, col);
            let Answer::Jump { target, .. } = answer else {
                panic!("{path} {row} at {col}: {answer:?}");
            };
            assert_eq!(
                (target.path, target.span.line),
                *expected.next().unwrap(),
                "{path} {row} at {col}: {target:?}"
            );
        }
    }
    assert_eq!(expected.len(), 0);
}

#[test]
fn python_first_function_can_observe_later_module_rebindings() {
    for (prefix, line) in [("", 1), ("# comment\n", 2)] {
        for (name, bindings, other) in [
            (
                "ping()",
                "def ping(): pass\nfrom dep import ping",
                ("dep.py", 1),
            ),
            (
                "item",
                "item = 1\nfor item in [2]: pass",
                ("app.py", line + 2),
            ),
        ] {
            let src = format!("{prefix}def read(): return {name}\n{bindings}\nprint(read())");
            let index = index("app.py", &src);
            let answer = index.lookup("app.py", line, 20);
            let Answer::Matches { targets, .. } = answer else {
                panic!("{src}: {answer:?}");
            };
            assert_eq!(
                targets
                    .iter()
                    .map(|t| (t.path, t.span.line))
                    .collect::<Vec<_>>(),
                [("app.py", line + 1), other]
            );
        }
    }
}

#[test]
fn python_defaults_run_outside_the_function_body() {
    let p = "app.py";
    jumps(
        p,
        "def ping(): pass
def get(ping=§ping): return §ping()
later = lambda ping=§ping: §ping()
def outer(ping):
    def inner(value=§ping):
        from dep import ping
        return §ping()
    return inner()
class Config:
    from dep import ping
    def get(self, ping: object=§ping): return §ping()",
        &[
            (p, 1),
            (p, 2),
            (p, 1),
            (p, 3),
            (p, 4),
            ("dep.py", 1),
            ("dep.py", 1),
            (p, 11),
        ],
    );
}

#[test]
fn python_class_lookup_follows_execution_order_and_skips_method_bodies() {
    let p = "app.py";
    jumps(
        p,
        "rate = 10
class Rates:
    before = §rate
    rate = §rate * 2
    total = §rate * 2
    def get(self, unit=§rate): return §rate
    later = lambda: §rate
    items = [§rate for i in range(§rate)]
    class Nested:
        value = §rate
    for rate in range(§rate):
        total += §rate
print(§rate)",
        &[
            (p, 1),
            (p, 1),
            (p, 4),
            (p, 4),
            (p, 1),
            (p, 1),
            (p, 1),
            (p, 4),
            (p, 1),
            (p, 4),
            (p, 11),
            (p, 1),
        ],
    );
}

#[test]
fn python_exception_alias_only_binds_in_the_handler() {
    let p = "app.py";
    jumps(
        p,
        "exc = Exception
def run():
    try: fail()
    except ValueError as exc:
        return §exc
    except TypeError as exc:
        return (lambda: §exc)()
print(§exc)
try: fail()
except §exc as exc:
    print(§exc)",
        &[(p, 4), (p, 6), (p, 1), (p, 1), (p, 10)],
    );
}

#[test]
fn python_with_aliases_bind_in_the_surrounding_scope() {
    let p = "app.py";
    jumps(
        p,
        "a = 1
def f():
    def inner(): return §a
    with open(path) as a:
        return inner()
def g():
    with pair() as (a, *rest), open(§a) as handle:
        print(§rest, §handle)
    return §a
with context(§a) as a:
    print(§a)",
        &[(p, 4), (p, 7), (p, 7), (p, 7), (p, 7), (p, 1), (p, 10)],
    );
}

#[test]
fn javascript_closures_see_later_lexical_bindings_in_their_block() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        jumps(
            p,
            "const value = 'outer';
function load() {
    const run = () => §value;
    const value = 'inner';
    {
        function read() { return §value; }
        let {name: value = 'local'} = source;
        read();
    }
    return [run(), §value];
}
const other = () => §value;",
            &[(p, 4), (p, 7), (p, 4), (p, 1)],
        );
    }
}

#[test]
fn python_class_comprehension_binds_its_own_target() {
    let p = "app.py";
    jumps(
        p,
        "value = 1
class Table:
    value = [1,2]
    rows = [§value
            for value in §value]
    def read(self): return §value",
        &[(p, 5), (p, 3), (p, 1)],
    );
}

#[test]
fn python_earlier_closure_can_run_in_the_handler() {
    let p = "app.py";
    jumps(
        p,
        "exc = 'global'
def run():
    def read(): return §exc
    try: fail()
    except ValueError as exc:
        return read()",
        &[(p, 5)],
    );
}

#[test]
fn python_conditional_class_assignment_can_leave_the_outer_binding() {
    let src = "rate = 1
class Rates:
    if flag:
        rate = 2
    total = rate";
    let index = index("app.py", src);
    let answer = index.lookup("app.py", 5, 13);
    assert!(
        matches!(&answer, Answer::Matches { targets, .. } if targets.iter().map(|t| t.span.line).collect::<Vec<_>>() == [1,4]),
        "{answer:?}"
    );
}

#[test]
fn javascript_switch_cases_share_a_scope_that_excludes_the_discriminant() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        jumps(
            p,
            "const value = 1;
function f() {
    const before = () => §value;
    switch (§value) {
        case 1:
            const read = () => §value;
            let value = 2;
            return [read(), §value];
        default: {
            const value = 3;
            return §value;
        }
    }
    return §value;
}",
            &[(p, 1), (p, 1), (p, 7), (p, 7), (p, 10), (p, 1)],
        );
    }
}

#[test]
fn javascript_var_belongs_to_the_function_body_across_blocks_and_loops() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        for statement in [
            "if (flag) { var value = 2; }",
            "for (var value of items) {}",
            "for (var value in items) {}",
            "for (var value = 0; value < 2; value++) {}",
            "switch (flag) { case true: var {value} = item; }",
        ] {
            for keyword in ["var", "let"] {
                let statement = statement.replace("var", keyword);
                let target = if keyword == "var" { 4 } else { 1 };
                jumps(
                    p,
                    &format!(
                        "const value = 1;
function f(flag, initial = §value) {{
    const before = () => §value;
    {statement}
    return [before(), §value];
}}
const after = §value;"
                    ),
                    &[(p, 1), (p, target), (p, target), (p, 1)],
                );
            }
        }
    }
}

#[test]
fn python_bare_annotations_do_not_replace_values() {
    let p = "app.py";
    jumps(
        p,
        "rate = 8
class Invoice:
    rate: int
    cost = §rate
    def quote(self, factor=§rate): return §rate
    rate: int = 7
    rate: int
    price = §rate
    def total(self, factor=§rate): return §rate",
        &[(p, 1), (p, 1), (p, 1), (p, 6), (p, 6), (p, 1)],
    );
}

#[test]
fn python_class_deletion_removes_values_and_imports_until_rebound() {
    let p = "app.py";
    jumps(
        p,
        "def ping(): pass
class C:
    ping = 1
    before = §ping
    del ping
    after = §ping
    from dep import ping
    def f(self, default=§ping): return §ping
    del ping
    def g(self, default=§ping): return §ping
    ping = 2
    final = §ping",
        &[
            (p, 3),
            (p, 1),
            ("dep.py", 1),
            (p, 1),
            (p, 1),
            (p, 1),
            (p, 11),
        ],
    );
}

#[test]
fn python_class_may_lose_an_earlier_value_on_a_conditional_path() {
    for statement in [
        "if flag: del rate",
        "try: run()\n    except Error as rate: pass",
    ] {
        let src = format!(
            "rate = 8
class Invoice:
    rate = 4
    {statement}
    total = rate"
        );
        let index = index("app.py", &src);
        let result = index.lookup("app.py", src.lines().count() as u32, 13);
        assert!(
            matches!(&result, Answer::Matches { targets, .. } if targets.iter().map(|t| t.span.line).collect::<Vec<_>>() == [1, 3]),
            "{src}: {result:?}"
        );
    }
}

#[test]
fn python_class_local_names_fall_back_to_globals_but_methods_capture_locals() {
    let p = "app.py";
    jumps(
        p,
        "rate = 20
def run():
    rate = 15
    class C:
        base = §rate
        rate = §rate + 1
        def val(self, amount=§rate): return §rate * amount
        del rate
        cost = §rate
    class D:
        rate: int
        cost = §rate
    class E:
        cost = §rate",
        &[(p, 1), (p, 1), (p, 6), (p, 3), (p, 1), (p, 1), (p, 3)],
    );
}

#[test]
fn python_receiver_lookup_checks_shadowing_before_treating_an_alias_as_a_module() {
    let p = "app.py";
    let src = "import dep as api
class Reader:
    def ping(self): pass
class C:
    before = api.ping()
    from other import api
    value = api.ping()
    def call(self, x=api.ping()):
        return api.ping()
def outer():
    def inner(): return api.ping()
    from other import instance as api
    return inner()";
    let index = index(p, src);
    for line in [5, 7, 8, 9, 11] {
        let col = src.lines().nth(line - 1).unwrap().find("ping").unwrap() + 1;
        let result = index.lookup(p, line as u32, col as u32);
        if matches!(line, 5 | 9) {
            assert!(
                matches!(&result, Answer::Jump { target, .. } if target.path == "dep.py"),
                "{line}: {result:?}"
            );
        } else {
            assert!(
                matches!(&result, Answer::Matches { targets, .. } if targets.iter().any(|t| t.path == p && t.span.line == 3)),
                "{line}: {result:?}"
            );
        }
    }
}

#[test]
fn python_conditional_deletion_can_restore_a_global_import() {
    let p = "app.py";
    let src = "from dep import ping
class C:
    from other import ping
    if flag: del ping
    value = ping()";
    let index = with_files(&[
        (p, src),
        ("dep.py", "def ping(): pass"),
        ("other.py", "def ping(): pass"),
    ]);
    let answer = index.lookup(p, 5, 13);
    assert!(
        matches!(&answer, Answer::Matches { targets, .. } if targets.iter().map(|t| t.path).collect::<Vec<_>>() == ["dep.py", "other.py"]),
        "{answer:?}"
    );
}

#[test]
fn python_nested_class_scopes_apply_to_module_receivers_too() {
    let p = "app.py";
    let src = "import dep as api
def outer():
    import other as api
    class C:
        before = api.ping()
        import third as api
        def f(self, n=api.ping()): return api.ping()
        del api
        after = api.ping()";
    let index = with_files(&[
        (p, src),
        ("dep.py", "def ping(): pass"),
        ("other.py", "def ping(): pass"),
        ("third.py", "def ping(): pass"),
    ]);
    for (line, col, path) in [
        (5, 22, "dep.py"),
        (7, 27, "third.py"),
        (7, 47, "other.py"),
        (9, 21, "dep.py"),
    ] {
        let answer = index.lookup(p, line, col);
        assert!(
            matches!(&answer, Answer::Jump { target, .. } if target.path == path),
            "{line} {col}: {answer:?}"
        );
    }
}

#[test]
fn javascript_named_expressions_are_private_and_declarations_remain_visible() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        for keyword in ["function", "function*", "async function", "async function*"] {
            jumps(
                p,
                &format!(
                    "function read() {{ return 7; }}
function run() {{
    const stream = {keyword} read(next = §read) {{
        return () => §read();
    }};
    const other = {keyword} read(
        read
    ) {{ return §read(); }};
    return [§read(), §stream(), §declared()];
    {keyword} declared() {{}}
}}"
                ),
                &[(p, 3), (p, 3), (p, 7), (p, 1), (p, 3), (p, 10)],
            );
        }
    }
}

#[test]
fn javascript_class_expression_binds_its_name_only_inside_the_class() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        jumps(
            p,
            "const Token = require('./outer');
const make = () => class Token {
    static current = §Token;
    static get(value = §Token) { return () => §Token; }
    static shadow(Token) { return new §Token(); }
    static nested() { const other = class Token { static self = §Token; };
        return §Token; }
};
const original = §Token;",
            &[(p, 2), (p, 2), (p, 2), (p, 5), (p, 6), (p, 2), (p, 1)],
        );
        let other = "class Token { call() { return this.fetch(); } }
const nested = class Token { static fetch() {} };";
        assert!(matches!(
            index(p, other).lookup(p, 1, 36),
            Answer::Matches { .. }
        ));
        for import in [
            "import * as Token from './dep';",
            "const Token = require('./dep');",
        ] {
            let src = format!(
                "{import}
function factory() {{
    return class Token {{
        static fetch() {{}}
        static call() {{ return Token.fetch(); }}
    }};
}}
Token.fetch();"
            );
            let index = with_files(&[(p, &src), ("dep.js", "export function fetch() {}")]);
            let answer = index.lookup(p, 5, 38);
            assert!(
                matches!(&answer, Answer::Matches { targets, .. }
                    if targets.iter().any(|t| t.path == p && t.span.line == 4)),
                "{p} {src}: {answer:?}"
            );
            assert!(
                matches!(index.lookup(p, 8, 7), Answer::Jump { target, .. } if target.path == "dep.js")
            );
        }
    }
}

#[test]
fn javascript_nested_methods_have_their_own_this_but_arrows_inherit_it() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        for expression in ["class", "class Outer", "class Inner", ""] {
            let comma = if expression.is_empty() { "," } else { "" };
            let src = format!(
                "class Outer {{
    get() {{ return 'outer'; }}
    create() {{
        return {expression} {{
            get() {{ return 'inner'; }}{comma}
            call() {{ return this.get() + (() => this.get())(); }}
        }};
    }}
    run() {{ return {{read: () => this.get()}}; }}
}}"
            );
            let index = index(p, &src);
            let inner = src.lines().nth(5).unwrap();
            for offset in [
                inner.find("this.get").unwrap(),
                inner.rfind("this.get").unwrap(),
            ] {
                let answer = index.lookup(p, 6, offset as u32 + 6);
                assert!(
                    matches!(&answer, Answer::Matches { targets, .. }
                        if targets.iter().any(|t| t.path == p && t.span.line == 5)),
                    "{p} {src}: {answer:?}"
                );
            }
            let answer = index.lookup(p, 9, 38);
            assert!(
                matches!(&answer, Answer::Jump { target, .. } if target.span.line == 2),
                "{p} {src}: {answer:?}"
            );
        }
        let src = "class Outer {
    get() { return 0; }
    make() {
        return function() {
            this.get = () => 1;
            return this.get();
        };
    }
    run() { return this.get(); }
}";
        let index = index(p, src);
        assert!(
            matches!(index.lookup(p, 6, 25), Answer::Matches { targets, .. }
            if targets.iter().any(|t| t.span.line == 5))
        );
        assert!(matches!(index.lookup(p, 9, 25), Answer::Jump { target, .. }
            if target.span.line == 2));
    }
}

#[test]
fn javascript_member_declarations_do_not_bind_bare_names() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        jumps(
            p,
            "function read() {}
const value = 'global';
const obj = {
    §read() { return §read(); }
};
const Data = class Reader {
    §read() { return §read(); }
    §value = §value;
};
class Source {
    §read() { return §read(); }
    §value = §value;
    §#read() { return this.§#read(); }
    [§read()]() { return §value; }
}",
            &[
                (p, 4),
                (p, 1),
                (p, 7),
                (p, 1),
                (p, 8),
                (p, 2),
                (p, 11),
                (p, 1),
                (p, 12),
                (p, 2),
                (p, 13),
                (p, 13),
                (p, 1),
                (p, 2),
            ],
        );
    }
}

#[test]
fn javascript_constructor_is_a_lexical_value() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        jumps(
            p,
            "class Model {}
function create(Model) { return new §Model(); }
function build() {
    const Model = create();
    return () => new §Model();
}
const Factory = class Model { make() { return new §Model(); } };
new §Model();
function make(obj) {
    obj.Model = function() {};
    return new §Model();
}
exports.Model = function() {};",
            &[(p, 2), (p, 4), (p, 7), (p, 1), (p, 1)],
        );
    }
}

#[test]
fn javascript_this_distinguishes_instance_and_static_members() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        jumps(
            p,
            "class Source {
    get() {}
    static get() {}
    field = this.§get();
    static value = this.§get();
    static { this.§get(); }
    read() { return () => this.§get(); }
    static read(x = this.§get()) {}
}",
            &[(p, 2), (p, 3), (p, 3), (p, 2), (p, 3)],
        );
        for (base, child) in [("", "static "), ("static ", "")] {
            let src = format!(
                "class Base {{
    {base}get() {{}}
}}
class Child extends Base {{
    {child}get() {{}}
    {base}read() {{ this.get(); }}
}}"
            );
            let index = index(p, &src);
            let answer = index.lookup(p, 6, 19 + base.len() as u32);
            assert!(
                matches!(&answer, Answer::Matches { targets, .. }
                if targets.iter().any(|t| t.span.line == 2)),
                "{p} {src}: {answer:?}"
            );
        }
    }
}

#[test]
fn javascript_computed_keys_use_the_surrounding_this() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        jumps(
            p,
            "class Outer {
    name() {}
    make() {
        class Inner {
            #name() {}
            [this.§name()]() { return this.§#name(); }
            static [this.§name()] = 0;
        }
        return { [this.§name()]() {} };
    }
}",
            &[(p, 2), (p, 5), (p, 2), (p, 2)],
        );
    }
}

#[test]
fn typescript_type_members_and_aliases_do_not_supply_runtime_values() {
    for p in ["app.ts", "app.tsx"] {
        jumps(
            p,
            "class Model {}
function create() {
    type Model = string;
    return new §Model();
}
class Source {
    get() {}
    values: { get(): string };
    read() { return this.§get(); }
}",
            &[(p, 1), (p, 7)],
        );
    }
}

#[test]
fn javascript_assign_lists_inline_replacements_on_the_target() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        let src = "function read() {}
const api = require('./dep');
function patch() {
    Object.assign(api, {read: () => 2});
}
api.read();
read();";
        let index = with_files(&[(p, src), ("dep.js", "exports.read = () => 1;")]);
        let answer = index.lookup(p, 6, 5);
        assert!(
            matches!(&answer, Answer::Matches { targets, .. }
            if targets.iter().any(|t| t.path == p && t.span.line == 4)
                && targets.iter().any(|t| t.path == "dep.js")),
            "{p}: {answer:?}"
        );
        assert!(matches!(index.lookup(p,7,1), Answer::Jump {target,..} if target.span.line == 1));
    }
}

#[test]
fn javascript_grouped_writes_and_object_assign_only_affect_the_target() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        for write in [
            "({fn: (api.read)} = {fn: other.read});",
            "({fn: ((api.read))} = source);",
            "[(api['read'])] = [other.read];",
            "Object.assign(api, {read: other.read});",
            "Object.assign((api), {'read': other.read});",
            "Object.assign(api, {}, {['read']: other.read});",
            "Object.assign(api, {read: other.read}, {another: true});",
            "Object.assign(api, {read() { return other.read(); }});",
            "Object.assign(api, {read});",
            "[(api.read)] = values;",
            "[...[(api.read)]] = [other.read];",
            "[...{0: (api.read)}] = [other.read];",
            "let key; [key, ...[(api.read)]] = [0, other.read];",
            "[(api.read)] /* swap */ = values;",
            "({nested: {fn: (api.read)}} = source);",
            "({fn: (api.read) = other.read} = source);",
            "({fn: (api.read) = other} = source);",
            "for ({fn: (api.read)} of values) {}",
        ] {
            let src = format!(
                "const api = require('./dep');
const other = require('./other');
const snapshot = {{fn: (api.keep), list: [...[(other.read)]]}};
{write}
api.read();
api.keep();
other.read();"
            );
            let index = with_files(&[
                (p, &src),
                ("dep.js", "exports.read = () => 1; exports.keep = () => 2;"),
                ("other.js", "exports.read = () => 3;"),
            ]);
            let answer = index.lookup(p, 5, 5);
            assert!(
                matches!(&answer, Answer::Matches { targets, .. }
                    if targets.iter().any(|t| t.path == "other.js")
                    && targets.iter().any(|t| t.path == "dep.js")),
                "{p} {write}: {answer:?}"
            );
            for (line, col, path) in [(6, 5, "dep.js"), (7, 7, "other.js")] {
                let answer = index.lookup(p, line, col);
                assert!(
                    matches!(&answer, Answer::Jump { target, .. } if target.path == path),
                    "{p} {write} {line}: {answer:?}"
                );
            }
        }
    }
}

#[test]
fn javascript_member_writes_make_require_targets_uncertain() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        let typed = [
            "Object.assign((($lib ?? {}) as any)!, other);",
            "(flag ? ($lib satisfies object) : {}).run = replacement;",
            "($lib as any).run = replacement;",
            "$lib!.run = replacement;",
        ];
        for write in [
            "$lib.run = replacement;",
            "Object.assign($lib, {})[key] = replacement;",
            "Object[method]($lib, source);",
            "Reflect[method]({}, key, replacement, $lib);",
            "Object.assign.call(...prefix, null, $lib, source);",
            "Object.assign.call(...prefix, $lib, source);",
            "Object.assign.apply(null, [...prefix, $lib, source]);",
            "Object.assign(Object($lib), source);",
            "Object.assign.apply(null, {0: $lib, 1: other, length: 2});",
            "Object.assign($lib, other);",
            "Object.assign($lib, {run: replacement});",
            "Object.assign($lib, {[key]: replacement});",
            "Object.assign($lib, {...other});",
            "($lib).run = () => 1;",
            "$lib['run'] ||= replacement;",
            "$lib[`run`] = replacement;",
            "$lib[key] = replacement;",
            "$lib[`r${key}`] = replacement;",
            "$lib['r' + 'un'] = replacement;",
            "$lib['r\\x75n'] = replacement;",
            "delete ($lib.run);",
            "delete $lib?.[key];",
            "++$lib.run;",
            "$lib.run--;",
            "({call: $lib.run = fallback} = source);",
            "[$lib['run']] = values;",
            "for ($lib.run of values) {}",
            "if (flag) { $lib.run = replacement; }",
            "function swap() { $lib.run = replacement; }",
        ]
        .into_iter()
        .chain(
            typed
                .into_iter()
                .filter(|_| matches!(p, "app.ts" | "app.tsx")),
        ) {
            let src = format!(
                "const $lib = require('./dep');
const call = () => $lib.run();
{write}
$lib.run();"
            );
            let index = with_files(&[(p, &src), ("dep.js", "exports.run = function() {};")]);
            for (line, column) in [(2, 25), (4, 6)] {
                let answer = index.lookup(p, line, column);
                assert!(
                    matches!(answer, Answer::Matches { .. }),
                    "{p} {src}: {answer:?}"
                );
            }
        }
    }
}

#[test]
fn javascript_member_writes_respect_the_binding_and_property() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        let src = "const lib = require('./outer');
function use() {
    const lib = require('./inner');
    lib.run = function stub() {};
    lib.run();
    lib.keep();
}
function change(lib) { lib[key] = value; Object.assign(lib, source); }
const named = class lib { static { lib.run = other; } };
const task = function lib() { delete lib.run; };
lib['other'] = lib.run;
lib.run.extra = value;
lib['$other'] = value; Object.assign({}, lib); Object.assign(lib.cache, source);
globalThis.Object.assign(...[{}, lib]); Reflect.set({}, 'keep', lib);
Object.assign.bind(null, lib, source); Object.assign.bind(lib, {})(lib);
Object.assign.bind(null, lib)({keep: 2}); Reflect.set.bind(null, lib, 'run')(fn, other);
Object.assign.apply(...prefix, [], [{}, lib], [lib, source]);
Object.assign.call(lib, {}, lib); Object.assign.apply(lib, [{}, lib]);
Reflect.apply(Object.assign, lib, [lib.cache, lib]); Object.assign(lib, {}).run();
Reflect.defineProperty(lib, 'keep', descriptor).run = fn;
other.assign.call(null, lib, source); Object.keys(lib).run = fn; (lib, other).run = fn;
Reflect.set(lib, 'run', replacement, other); Reflect.get(lib, 'run');
Object.assign(lib, {['keep']: lib.run}); other.assign(lib, source);
lib.run();";
        let index = with_files(&[
            (p, src),
            ("outer.js", "exports.run = function() {};"),
            (
                "inner.js",
                "exports.run = function() {}; exports.keep = function() {};",
            ),
        ]);
        let answer = index.lookup(p, 5, 9);
        assert!(
            matches!(&answer, Answer::Matches { targets, .. }
            if targets.iter().any(|t| t.path == p && t.span.line == 4)),
            "{p}: {answer:?}"
        );
        for (line, column, path) in [
            (6, 9, "inner.js"),
            (11, 20, "outer.js"),
            (24, 5, "outer.js"),
        ] {
            let answer = index.lookup(p, line, column);
            assert!(
                matches!(&answer, Answer::Jump { target, .. } if target.path == path),
                "{p} {line}: {answer:?}"
            );
        }
    }
}

#[test]
fn javascript_require_needs_an_initialized_and_unambiguous_receiver() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        for src in [
            "function f(api, flag) { api.§read(); if (flag) { var api = require('./dep'); } }",
            "function f(custom) { if (!custom) { var api = require('./dep'); }
             else { api = custom; return api.§read(); } }",
            "function f(flag) { if (flag) var api = require('./dep'); api.§read(); }",
            "function f(x) { switch(x) { case 0: var api = require('./dep'); break;
             default: api.§read(); } }",
            "let api = require('./dep'); api = other; api.§read();",
            "var api = require('./dep'); var api = other; api.§read();",
            "let api = require('./dep'); ({api} = other); api.§read();",
            "let api = require('./dep'); ({fn: (api)} = other); api.§read();",
            "let api = require('./dep'); [(api)] = items; api.§read();",
            "let api = require('./dep'); for (api of items) api.§read();",
            "let api = require('./dep'); const get = () => api.§read(); api = other; get();",
            "let api = require('./dep'); function change() { api = other; } change(); api.§read();",
            "function f(api) { run(); var api = require('./dep'); function run() { api.§read(); } }",
            "let api = require('./dep'); api ||= other; api.§read();",
            "let api = require('./dep'); [api] = items; api.§read();",
            "let api = require('./dep'); (api) = other; api.§read();",
            "const api = require('./dep'); $api.§read();",
            "function f(require) { const api = require('./dep'); api.§read(); }",
            "const api = require('./dep'); { const api = other; api.§read(); }",
            "import * as api from './dep'; function f() { api.§read(); var api = require('./other'); }",
            "const api = require('./dep'); const f = function* api() { api.§read(); };",
        ] {
            let (before, _) = src.split_once('§').unwrap();
            let line = before.lines().count() as u32;
            let col = before.lines().last().unwrap().len() as u32 + 1;
            let index = with_files(&[
                (p, &src.replace('§', "")),
                ("dep.js", "exports.read = function() {};"),
                ("other.js", "exports.read = function() {};"),
            ]);
            let answer = index.lookup(p, line, col);
            assert!(
                matches!(answer, Answer::Matches { .. }),
                "{p} {src}: {answer:?}"
            );
        }
    }
}

#[test]
fn javascript_require_follows_the_variable_scope() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        let src = "function load(flag) {
    const get = () => api.read();
    if (flag) { var api = require('./inner'); api.read(); }
    return get();
}
function other(flag) {
    const api = require('./outer');
    const get = () => api.read();
    switch (flag) {
        case true: const api = require('./inner'); break;
    }
    return get();
}
import * as api from './outer';
function nested() { let api = require('./inner'); return api.read(); }
function stable() {
    var api = require('./inner');
    function shadow(api) { api = other; }
    return api.read();
}
api.read();
export const client = require('./inner');
client.read();";
        let index = with_files(&[
            (p, src),
            ("inner.js", "export function read() {}"),
            ("outer.js", "export function read() {}"),
        ]);
        assert!(matches!(index.lookup(p, 2, 27), Answer::Matches { .. }));
        for (line, col, path) in [
            (3, 51, "inner.js"),
            (8, 27, "outer.js"),
            (15, 62, "inner.js"),
            (19, 16, "inner.js"),
            (21, 5, "outer.js"),
            (23, 8, "inner.js"),
        ] {
            let answer = index.lookup(p, line, col);
            assert!(
                matches!(&answer, Answer::Jump { target, .. } if target.path == path),
                "{p} {line}: {answer:?}"
            );
        }
    }
}

#[test]
fn python_annotated_instance_field_still_has_a_declaration() {
    let p = "app.py";
    jumps(
        p,
        "rate = 8
@dataclass
class Invoice:
    rate: int
    def quote(self, factor=§rate): return self.§rate * factor",
        &[(p, 1), (p, 4)],
    );
}

#[test]
fn javascript_this_replacements_compete_only_on_the_written_receiver() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        for write in [
            "this['read'] = () => 1",
            "(this).read = () => 1",
            "((this.read)) = () => 1",
            "(() => { this.read = () => 1; })()",
            "Object.assign(this, {read: () => 1})",
            "Object.assign(this, {...other, read: () => 1})",
            "Object.assign((this), {['read']: () => 1}, {keep: 2})",
            "(Object.assign)((this), ({['read']: () => 1}))",
            "Object['assign'](this, {read() { return 1; }})",
            "Object.defineProperty(this, ('read'), {value: () => 1})",
            "Object.defineProperties(this, {read: {value: () => 1}})",
            "Reflect.defineProperty(this, 'read', {value: () => 1})",
            "Reflect.set(this, 'read', () => 1)",
            "globalThis.Object.assign(this, {read() {}})",
            "globalThis['Reflect'].set(...[this, 'read', fn])",
            "Object.assign(...[this, ...[{read() {}}]])",
            "Reflect.set({}, 'read', fn, this)",
            "Reflect.set(...[{}, 'read', , this])",
            "Object.assign(this, {version: 2}).read = fn",
            "Object.defineProperty.call(null, this, 'read', descriptor)",
            "Reflect.apply(Reflect.set, null, [{}, 'read', fn, Object.assign(this, {})])",
        ] {
            for (context, changed, original, intact, other) in
                [("constructor()", 5, 2, 6, 3), ("static", 6, 3, 5, 2)]
            {
                let src = format!(
                    "class Reader {{
read() {{}}
static read() {{}}
{context} {{ {write}; }}
load() {{ this.read(); }}
static load() {{ this.read(); }}
}}"
                );
                let index = index(p, &src);
                let lookup = |line| index.lookup(p, line, if line == 5 { 15 } else { 22 });
                let answer = lookup(changed);
                assert!(
                    matches!(&answer, Answer::Matches { targets, .. }
                    if [original,4].iter().all(|line| targets.iter().any(|t| t.span.line == *line))),
                    "{p} {src}: {answer:?}"
                );
                assert!(
                    matches!(lookup(intact), Answer::Jump {target,..} if target.span.line == other),
                    "{p} {src}"
                );
            }
        }
    }
}

#[test]
fn javascript_class_and_prototype_writes_respect_the_receiver() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        for (write, changed, intact, original) in [
            ("Reader.prototype.read = () => 1", 4, 5, 3),
            (
                "Object.defineProperty((Reader.prototype), 'read', {value: () => 1})",
                4,
                5,
                3,
            ),
            ("(Reader['prototype'])['read'] = () => 1", 4, 5, 3),
            ("Object.assign(Reader.prototype, {read() {}})", 4, 5, 3),
            ("Reflect.set(...[Reader.prototype, 'read', fn])", 4, 5, 3),
            ("Object.assign(Reader.prototype, {}).read = fn", 4, 5, 3),
            ("Object.assign.apply(null, [Reader, {read: fn}])", 5, 4, 2),
            ("Object.assign(Reader, {}).prototype.read = fn", 4, 5, 3),
            ("Reader['read'] = () => 1", 5, 4, 2),
            (
                "Object.defineProperty(Reader, 'read', {value: () => 1})",
                5,
                4,
                2,
            ),
        ] {
            let src = format!(
                "class Reader {{
read() {{}}
static read() {{}}
load() {{ this.read(); }}
static load() {{ this.read(); }}
}}
{write};"
            );
            let index = index(p, &src);
            let lookup = |line| index.lookup(p, line, if line == 4 { 15 } else { 22 });
            let answer = lookup(changed);
            assert!(
                matches!(&answer, Answer::Matches { targets, .. }
                if targets.iter().any(|t| t.span.line == 7)),
                "{p} {src}: {answer:?}"
            );
            assert!(
                matches!(lookup(intact), Answer::Jump {target,..} if target.span.line == original),
                "{p} {src}"
            );
        }
    }
}

#[test]
fn javascript_inherited_instance_properties_compete_with_prototype_methods() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        for field in [
            "read = () => 1;",
            "['read'] = () => 1;",
            "constructor() { this.read = () => 1; }",
            "constructor() { Object.assign(this, {read: () => 1}); }",
        ] {
            for base in ["class Base", "const Base = class"] {
                let src = format!(
                    "{base} {{
{field}
}};
class Reader extends Base {{
read() {{}}
load() {{ this.read(); }}
}}"
                );
                let index = index(p, &src);
                let answer = index.lookup(p, 6, 15);
                assert!(
                    matches!(&answer, Answer::Matches { targets, .. }
                if [2,5].iter().all(|line| targets.iter().any(|t| t.span.line == *line))),
                    "{p} {src}: {answer:?}"
                );
            }
        }
        jumps(
            p,
            "class Base { static read = () => 1; [key]() {} }
class Reader extends Base {
read() {}
constructor() { super(); Object.assign(this, {keep() {}}); }
load() { this.§read(); }
}
function other(Reader) { Reader.prototype.read = () => 2; }",
            &[(p, 3)],
        );
    }
}

#[test]
fn javascript_grouped_and_descriptor_writes_compete_with_require() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        let unrelated = "({ read() {} });".repeat(70);
        for write in [
            "Object.assign.apply(null, {1: {read: patch.read}, length: 2, 0: api})",
            "Reflect.apply(Object.assign, null, Array.of(api, patch))",
            "Object.assign(...Array.of(api, patch))",
            "Object.assign.apply(null, [api].concat(patch))",
            "Object.assign.apply(null, [].concat([api], [{read: patch.read}]))",
            "Object.assign(...Array.of(api ?? {}).concat([], {read: patch.read}))",
            "Reflect.set.apply(null, {'0': {}, [1]: 'read', 2: patch.read, 3: api, length: 4})",
            "Object.assign(api ?? {}, patch)",
            "Object.assign(new Object(api), patch)",
            "Object.assign.apply(null, [flag ? api : {}, patch])",
            "Object.assign.bind(null, api || {})(patch)",
            "Reflect.apply(Object.assign, null, [maybe ?? api, patch])",
            "Reflect.set({}, 'read', patch.read, flag && api)",
            "Object.assign((tmp = api), {read: patch.read})",
            "Object.assign((tmp ||= api), {read: patch.read})",
            "Object.assign(flag ? {} : (0, api), {}).read = patch.read",
            "(flag ? Object(api) : {})['read'] = patch.read",
            "(flag && api || {}).read = patch.read",
            "(tmp ??= api).read = patch.read",
            "(new globalThis.Object(api) ?? {}).read = patch.read",
            "(0, Object.assign(api, {})).read = patch.read",
            "Object.assign.apply(...prefix, [], [api, patch])",
            "Reflect.apply(Object.assign, ...prefix, [], [api, patch])",
            "Reflect.apply(...prefix, Object.assign, null, [api, patch])",
            "Object.defineProperty.apply(...prefix, [], [api, 'read', {value: patch.read}])",
            "Reflect.set.apply(...prefix, [], [api, 'read', patch.read])",
            "Object.assign.apply(...prefix, [api, patch], [])",
            "Object.assign.bind(null, api)(patch)",
            "Object.assign.bind(null, api, patch).call()",
            "Object.assign.bind(null, api, patch).apply(null)",
            "const sources = [patch]; Object.assign.bind(null, api).apply(null, sources)",
            "Reflect.apply(Function.prototype.bind, Object.assign, [null, api])(patch)",
            "Object.assign.bind(...prefix, null, api)({read: patch.read})",
            "Object.assign.bind(null, ...prefix, api)({read: patch.read})",
            "Object.assign.apply(...prefix, [], [api, {version: 2}]).read = patch.read",
            "Object.assign.apply(...prefix, [api, {read: patch.read}], [api, {version: 3}])",
            "Object.assign.bind(null)(api, patch)",
            "Object.assign.bind(null, api).call(null, patch)",
            "Object.assign.bind(null).apply(null, [api, patch])",
            "Reflect.apply(Object.assign.bind(null, api), null, [patch])",
            "Object.assign.call.bind(Object.assign)(null, api, patch)",
            "Object.assign.bind(null).bind(null, api)(patch)",
            "Object.assign.bind(null, api)({version: 2}).read = patch.read",
            "Reflect.set.bind(null, {}, 'read')(patch.read, api)",
            "Object.assign.apply(...prefix, null, [api, patch])",
            "Reflect.apply(Object.assign, null, ...prefix, [api, patch])",
            "Object.assign.apply(...prefix, [api, patch])",
            "Object.assign(api, {version: 2}).read = patch.read",
            "Object.assign(Object.assign(api, {version: 2}), patch)",
            "Object.assign.apply(Object, [api, patch])",
            "Object.defineProperty(api, 'version', {value: 2})['read'] = patch.read",
            "Reflect.set(api, 'read', patch.read, Object.assign(api, {version: 2}))",
            "Object.assign.call(null, api, patch)",
            "Reflect.apply(Object.assign, null, [api, patch])",
            "Object.assign((0, api), patch)",
            "(globalThis.Object?.['assign'])?.call?.(null, ...[api, {read: patch.read}])",
            "Reflect.apply(Object.defineProperties, null, [...[api], {read: {value: patch.read}}])",
            "Object.assign.apply(null, [api, {version: 2}]).read = patch.read",
            "Object.assign(Object.defineProperties(api, {}), {read: patch.read})",
            "Reflect.apply.call(null, Object.assign, null, [api, patch])",
            "Reflect.apply(Function.prototype.call, Object.assign, [null, api, patch])",
            "Object.seal(api).read = patch.read",
            "(0, Object.assign)(api, {read: patch.read})",
            "(Object.assign)((api), patch)",
            "(Object['assign'])((api), {read: patch.read})",
            "Object.defineProperty(api, 'read', {value: patch.read})",
            "((Object).defineProperty)(api, ('read'), {value: patch.read})",
            "Object['defineProperties'](api, {['read']: {value: patch.read}})",
            "Reflect.defineProperty(api, 'read', {value: patch.read})",
            "Reflect.set(api, 'read', patch.read)",
            "globalThis.Object.assign(api, patch)",
            "Object.assign(...[api, patch])",
            "Object.assign(...[], ...[(api)], {read: patch.read})",
            "Reflect.set({}, 'read', patch.read, api)",
            "Object.defineProperty(...[api, 'read', {value: patch.read}])",
        ] {
            let src = format!(
                "const api = require('./dep');
const patch = require('./patch');
{write};
api.read();
api.keep();
patch.read();"
            );
            let index = with_files(&[
                (p, &src),
                ("dep.js", "exports.read = () => 1; exports.keep = () => 2;"),
                ("patch.js", "exports.read = () => 3;"),
                ("unrelated.js", &unrelated),
            ]);
            let answer = index.lookup(p, 4, 5);
            assert!(
                matches!(&answer, Answer::Matches { targets, .. }
                if ["dep.js", "patch.js"].iter().all(|path| targets.iter().any(|t| t.path == *path))),
                "{p} {src}: {answer:?}"
            );
            if !write.contains("patch)") && !write.contains("patch]") {
                assert!(
                    matches!(index.lookup(p, 5, 5), Answer::Jump {target,..} if target.path == "dep.js")
                );
            }
            assert!(
                matches!(index.lookup(p, 6, 7), Answer::Jump {target,..} if target.path == "patch.js")
            );
        }
    }
}

#[test]
fn javascript_visible_call_alternatives_preserve_argument_positions() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        for write in [
            "Object.assign(...(api ? [api, patch] : []))",
            "Object.assign.apply(null, api ? [api, patch] : [])",
            "Object.assign(...([api, patch] || []))",
            "Object.assign(...[...(flag ? [] : [api]), patch])",
            "Object.assign(...(flag ? [] : [api]).concat([patch]))",
            "Object.assign(...[].concat(flag ? [api, patch] : []))",
            "(api ? Object.assign : Object.defineProperties)(api, patch)",
            "Reflect.apply(api ? Object.assign : Object.defineProperties, null, [api, patch])",
            "(flag ? Object : other).assign(api, patch)",
            "(flag ? Object.assign : other).bind(null, api)(patch)",
            "Object.assign.apply(null, {0:api,1:patch,length:2.0})",
            "Object.assign.apply(null, {0x0:api,1:patch,length:0x2})",
            "Object.assign.apply(null, {[(0b0)]:api,1:patch,length:'2'})",
            "Object.assign.apply(null, {[flag ? 0 : 2]:api,1:patch,length:flag ? 2 : 0})",
            "Object.assign.apply(null, {[index]:api,1:patch,length})",
            "Object.assign.apply(null, {...{0:api},1:patch,length:2})",
            "Object.assign.apply(null, {...[api,patch],length:2})",
            "Object.assign.apply(null, {[0 && 1]:api,1:patch,length:2})",
            "globalThis[ok ? 'Object' : 'Reflect'].assign(api,patch)",
            "Object.assign.apply(null, {0:api,1:patch,length:1+1})",
            "Object.assign[flag ? 'apply' : 'call'](null, [api,patch])",
            "Reflect.apply(...(flag ? [Object.assign,null,[api,patch]] : []))",
        ] {
            let src = format!(
                "const api = require('./dep');
const patch = require('./patch');
{write};
api.read(); patch.read();"
            );
            let index = with_files(&[
                (p, &src),
                ("dep.js", "exports.read = () => 1;"),
                ("patch.js", "exports.read = () => 2;"),
            ]);
            let answer = index.lookup(p, 4, 5);
            assert!(
                matches!(&answer, Answer::Matches { targets, .. }
                if ["dep.js", "patch.js"].iter().all(|path| targets.iter().any(|t| t.path == *path))),
                "{p} {write}: {answer:?}"
            );
            assert!(
                matches!(index.lookup(p, 4, 19), Answer::Jump {target,..} if target.path == "patch.js"),
                "{p} {write}"
            );
        }
    }
}

#[test]
fn javascript_unaffected_call_alternatives_still_jump() {
    let src = "const api = require('./dep');
Object.assign(...(ok ? [api, {other: 1}] : [{}, api, patch]));
Object.assign.apply(null, {0:api, 1:patch, length:1.9});
Object.assign.apply(null, {0:api, 1:patch, length:0x1});
Object.assign.apply(null, {'00':api, 1:patch, length:2});
Object.assign.apply(null, {0:api, 0:{}, 1:patch, length:2});
Object.assign(api, ok ? {other: 1} : {more: 2});
Object.assign(api, {...{other: 1}});
(ok ? Object.keys : Object.values)(api);
api.read();";
    let index = with_files(&[("app.js", src), ("dep.js", "exports.read = fn;")]);
    assert!(
        matches!(index.lookup("app.js", 10, 5), Answer::Jump {target,..} if target.path == "dep.js")
    );
}

#[test]
fn javascript_call_alternatives_never_publish_a_partial_index() {
    let choices = "...(ok ? [] : [api]),".repeat(12);
    let src = format!("Object.assign({choices} patch)");
    assert!(matches!(
        Grammar::Javascript.symbols(&src, Instant::now() + Duration::from_secs(5)),
        Err(rvw_intelligence::Limit::Captures)
    ));
}

#[test]
fn javascript_only_objects_returned_by_the_expression_compete() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        for target in ["flag ? a : b", "a || b", "a ?? b", "(flag && a) || b"] {
            let src = format!(
                "const a = require('./first');
const b = require('./second');
const flag = require('./control');
Object.assign({target}, {{read: fn}});
({target}).write = fn;
Object.assign((flag, a), {{keep: fn}});
(flag && b).keep = fn;
Object.assign(flag.cache ?? {{}}, source);
Object.assign.apply(null, {{1: flag, 0: {{}}, length: 2}});
Object.assign.apply(null, {{0: flag, 1: source, length: 1}});
Object.assign(...Array.of({{}}, flag));
Object.assign.apply(null, [{{}}].concat(flag));
Object.assign.apply(null, other.concat(flag, source));
a.read(); b.read(); flag.read();
a.write(); b.write(); flag.write();
flag.keep();"
            );
            let module = "exports.read = fn; exports.write = fn; exports.keep = fn;";
            let index = with_files(&[
                (p, &src),
                ("first.js", module),
                ("second.js", module),
                ("control.js", module),
            ]);
            for (line, second, control) in [(14, 13, 26), (15, 14, 28)] {
                for column in [3, second] {
                    let answer = index.lookup(p, line, column);
                    assert!(
                        matches!(answer, Answer::Matches { .. }),
                        "{p} {target}: {answer:?}"
                    );
                }
                assert!(
                    matches!(index.lookup(p, line, control), Answer::Jump {target,..} if target.path == "control.js")
                );
            }
            assert!(
                matches!(index.lookup(p, 16, 6), Answer::Jump {target,..} if target.path == "control.js")
            );
        }
    }
}

#[test]
fn javascript_unknown_writes_leave_private_and_other_receivers_intact() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        for write in [
            "this[key] = fn",
            "Object.assign(...prefix, this, source)",
            "Reflect.set(...prefix, this, key, fn)",
            "Reflect.set(this, ...args)",
            "Object.assign(this, source)",
            "Object.defineProperty(this, key, descriptor)",
        ] {
            let src = format!(
                "class Reader {{
read() {{}}
#read() {{}}
constructor(key, fn, source, descriptor) {{ {write}; }}
load() {{ this.read(); this.#read(); }}
}}"
            );
            let index = index(p, &src);
            assert!(
                matches!(index.lookup(p, 5, 15), Answer::Matches { .. }),
                "{p} {src}"
            );
            assert!(
                matches!(index.lookup(p, 5, 28), Answer::Jump {target,..} if target.span.line == 3)
            );
        }
        let src = "class Reader {
read() {}
static read() {}
static { Object.assign(this.prototype, {read() {}}); }
load() { this.read(); }
static load() { this.read(); }
}";
        let index = index(p, src);
        assert!(
            matches!(index.lookup(p, 5, 15), Answer::Matches {targets,..}
            if targets.iter().any(|t| t.span.line == 4))
        );
        assert!(
            matches!(index.lookup(p, 6, 22), Answer::Jump {target,..} if target.span.line == 3)
        );
    }
}

#[test]
fn javascript_computed_class_keys_can_replace_public_methods() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        for member in ["[key] = () => 1;", "[key]() {}", "['re' + 'ad'] = () => 1;"] {
            let src = format!(
                "const key = 'read';
class Reader {{
read() {{}}
{member}
load() {{ this.read(); }}
static read() {{}}
static load() {{ this.read(); }}
}}"
            );
            let index = index(p, &src);
            assert!(
                matches!(index.lookup(p, 5, 15), Answer::Matches { targets, .. }
                if targets.iter().any(|t| t.span.line == 3)),
                "{p} {src}"
            );
            assert!(
                matches!(index.lookup(p, 7, 22), Answer::Jump { target, .. }
                if target.span.line == 6),
                "{p} {src}"
            );
        }
    }
}

#[test]
fn javascript_computed_base_field_can_hide_a_derived_method() {
    for p in ["app.js", "app.jsx", "app.ts", "app.tsx"] {
        let src = "const key = 'refresh';
class Parent { [key] = () => 'parent'; }
class Child extends Parent {
refresh() { return 'child'; }
run() { this.refresh(); }
}";
        assert!(
            matches!(index(p, src).lookup(p, 5, 14), Answer::Matches { targets, .. }
            if targets.iter().any(|t| t.span.line == 4)),
            "{p}"
        );
    }
}
