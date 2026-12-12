use rvw_intelligence::{
    Grammar,
    navigation::{Answer, Index},
};
use std::time::{Duration, Instant};

fn index(path: &str, src: &str) -> Index {
    let mut index = Index::default();
    for (file, source) in [(path, src), ("dep.py", "def ping(): pass")] {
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
