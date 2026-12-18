//! A method card needs a receiver binding and a declaration on that exact owner.
use rvw_intelligence::{
    Grammar,
    navigation::{Answer, Badge, Index, Kind},
};
use std::time::{Duration, Instant};

const PATHS: [&str; 4] = ["main.js", "main.jsx", "main.ts", "main.tsx"];

fn add(index: &mut Index, path: &str, source: &str) {
    let symbols = Grammar::detect(path, "")
        .unwrap()
        .symbols(source, Instant::now() + Duration::from_secs(5))
        .unwrap();
    index.insert(path.into(), symbols.into(), false);
}

// Check both the answer sent with the file and the full single-position lookup.
fn check(path: &str, marked: &str, lines: &[u32]) {
    let mut index = Index::default();
    add(&mut index, path, &marked.replace('§', ""));
    add(&mut index, "other.js", "class Printer { printLabel() {} }");
    let mut expected = lines.iter();
    for (i, row) in marked.lines().enumerate() {
        let mut column = 1;
        for ch in row.chars() {
            if ch != '§' {
                column += 1;
                continue;
            }
            let line = i as u32 + 1;
            let dest = *expected.next().unwrap();
            let link = index
                .links(path)
                .find(|l| l.span.line == line && l.span.columns[0] == column)
                .unwrap();
            let full = index.lookup(path, line, column);
            if dest == 0 {
                assert!(
                    matches!(link.answer, Answer::NameOnly),
                    "{path} {marked} {row}: {:?}",
                    link.answer
                );
                assert!(
                    matches!(&full, Answer::Matches {badge: Badge::BestMatches, targets, ..} if !targets.is_empty()),
                    "{path} {marked} {row}: {full:?}"
                );
            } else {
                for answer in [link.answer, full] {
                    assert!(
                        matches!(&answer, Answer::Jump {badge: Badge::Scoped, target}
                        if target.path == path && target.span.line == dest && target.kind == Some(Kind::Method)
                            && target.signature == Some(marked.lines().nth(dest as usize - 1).unwrap().trim())),
                        "{path} {marked} {row}: {answer:?}"
                    );
                }
            }
        }
    }
    assert_eq!(expected.len(), 0);
}

#[test]
fn lexical_and_inline_constructors_preload_the_declared_instance_method() {
    for path in PATHS {
        check(
            path,
            "class Printer {
    static printLabel() {}
    printLabel() {}
}
class WindowPane { printLabel() {} }
const printer = new Printer();
printer.§printLabel();
new Printer().§printLabel();
(new Printer()).§printLabel();
let pane = new WindowPane();
pane.§printLabel();
function run(Printer) { printer.§printLabel(); new Printer().§printLabel(); }
function shadow(printer) { printer.§printLabel(); }",
            &[3, 3, 3, 5, 3, 0, 0],
        );
    }
}

#[test]
fn simple_parameter_and_matching_annotation_support_forward_class_declarations() {
    for path in ["main.ts", "main.tsx"] {
        check(
            path,
            "function scan(searcher: Searcher, text: string) {
    searcher.§reset(0);
    while (searcher.§next(text)) {}
    const local: Searcher = new Searcher();
    local.§reset(0);
    const read = () => local.§next(text);
}
class Searcher {
    reset(offset: number) {}
    next(text: string) {}
}
class Other { next() {} }",
            &[9, 10, 9, 10],
        );
    }
}

#[test]
fn documentation_survives_a_partial_snapshot_and_where_used_stays_syntactic() {
    for path in PATHS {
        let mut index = Index::default();
        add(
            &mut index,
            path,
            "class Printer {
    /** Prints a label. */
    printLabel() {}
}
const item = new Printer();
item.printLabel();
unknown.printLabel();",
        );
        index.incomplete = true;
        let link = index
            .links(path)
            .find(|l| l.span.line == 6 && l.span.columns[0] == 6)
            .unwrap();
        assert!(
            matches!(&link.answer, Answer::Jump { badge: Badge::Scoped, target }
            if target.documentation == Some("Prints a label.") && target.container == Some("Printer")
                && target.signature == Some("printLabel() {}")),
            "{path}: {:?}",
            link.answer
        );
        assert!(
            matches!(index.lookup(path, 7, 9), Answer::Matches { badge: Badge::BestMatches, targets, .. } if targets.len() == 1)
        );
        assert!(
            matches!(index.references(path, 6, 6, 0), Answer::Matches {badge: Badge::Syntactic, targets, ..} if targets.iter().map(|t| t.span.line).eq([6, 7]))
        );
    }
}

#[test]
fn receiver_and_constructor_shadowing_follow_their_own_lexical_sites() {
    for path in PATHS {
        check(path,
            "class Printer {
    printLabel() {}
}
const item = new Printer();
function nested(Printer) {
    item.§printLabel();
    const other = new Printer();
    other.§printLabel();
}
{
    class Printer {
        printLabel() {}
    }
    const local = new Printer();
    local.§printLabel();
    item.§printLabel();
}
function run(item) { item.§printLabel(); }
function destructure({item}) { item.§printLabel(); }
function catching() { try {} catch (item) { item.§printLabel(); } }
function late() { item.§printLabel(); const item = new Printer(); }
function before() { const local = new Printer(); class Printer { printLabel() {} } local.§printLabel(); }
item.§printLabel();",
            &[2,0,12,2,0,0,0,0,0,2]);
    }
}

#[test]
fn static_block_declarations_stay_in_the_block() {
    for path in PATHS {
        check(
            path,
            "class Device {
    start() {}
}
class Runner {
    static {
        class Device {
            start() {}
        }
        new Device().§start();
    }
    static { new Device().§start(); }
    run() { new Device().§start(); }
}",
            &[7, 2, 2],
        );
    }
    for path in ["main.ts", "main.tsx"] {
        check(
            path,
            "class Device { start() {} }
class Runner {
    static { class Device { start() {} } }
    run(device: Device) { device.§start(); }
}",
            &[1],
        );
    }
}

#[test]
fn instance_writes_are_specific_to_the_binding_and_property() {
    for path in PATHS {
        check(
            path,
            "class Printer {
    printLabel() {}
    open() {}
}
const first = new Printer(), second = new Printer();
first.open = () => true;
first.§open();
first.§printLabel();
second.§open();
function patch(first) { first.printLabel = other; }
function shadow() { const second = new Printer(); second.open = other; second.§open(); }
second.§open();",
            &[0, 2, 3, 0, 3],
        );
        for write in [
            "item = other;",
            "[item] = others;",
            "for (item of items) {}",
            "({item} = others);",
            "item.printLabel = other;",
            "item: { item.printLabel = other; }",
            "item.printLabel++;",
            "delete item.printLabel;",
            "item[key] = other;",
            "item['printLabel'] = other;",
            "({label: item.printLabel} = other);",
            "Object.assign(item, { printLabel: other });",
            "Object.defineProperty(item, 'printLabel', descriptor);",
            "Reflect.set(item, key, other);",
            "Reflect.set(other, 'printLabel', f, item);",
            "Object.defineProperties(item, descriptors);",
            "Object.assign.call(null, item, patch);",
            "const alias = item; alias.printLabel = other;",
            "function patch(copy = item) { copy.printLabel = other; }",
            "const [copy] = [item]; copy.printLabel = other;",
            "let copy; [copy] = [item]; copy.printLabel = other;",
            "const {x: copy} = {x: item}; copy.printLabel = other;",
            "const {item: copy} = {item}; copy.printLabel = other;",
            "const {copy = item} = {}; copy.printLabel = other;",
            "const alias = Object.assign(item, {}); alias.printLabel = other;",
            "const alias = Object.seal(Object(item)); alias.printLabel = other;",
            "const alias = new Object(item); alias.printLabel = other;",
            "Object.setPrototypeOf(item, other);",
            "item.__proto__ = other;",
            "Reflect.setPrototypeOf(item, other);",
            "Object.getPrototypeOf(item).printLabel = other;",
            "item.constructor.prototype.printLabel = other;",
        ] {
            let source = format!(
                "class Printer {{ printLabel() {{}} }}\nfunction change() {{ {write} }}\nlet item = new Printer();\nitem.§printLabel();"
            );
            check(path, &source, &[0]);
        }
    }
}

#[test]
fn parameter_defaults_can_copy_an_earlier_typed_receiver() {
    for path in ["main.ts", "main.tsx"] {
        check(
            path,
            "class Printer { printLabel() {} }
function patch(p: Printer, copy = p) {
    copy.printLabel = other;
    p.§printLabel();
}
function untouched(p: Printer) { p.§printLabel(); }",
            &[0, 1],
        );
    }
}

#[test]
fn loops_literals_and_fields_can_copy_an_instance_or_its_prototype() {
    for path in PATHS {
        for copy in [
            "for (const copy of [first, second]) copy.send = other;",
            "for (const copy of Array.of(first, second)) copy.send = other;",
            "for (const copy of new Array(first, second)) copy.send = other;",
            "for (const copy of [first].concat(second)) copy.send = other;",
            "let copy; for (copy of [first, second]) copy.send = other;",
            "for (const copy of [Wire.prototype]) copy.send = other;",
            "const items = [first, second]; items[0].send = items[1].send = other;",
            "const a = [first][0], b = ({value: second}).value; a.send = b.send = other;",
            "const items = {first, nest: [second]}; items.first.send = items.nest[0].send = other;",
            "class Box { static a = first; b = second; } Box.a.send = new Box().b.send = other;",
        ] {
            check(
                path,
                &format!(
                    "class Wire {{ send() {{}} }}
const first = new Wire(), second = new Wire();
{copy}
first.§send(); second.§send();"
                ),
                &[0, 0],
            );
        }
    }
    for path in ["main.ts", "main.tsx"] {
        check(
            path,
            "class Buffer { refresh() {} }
const buffer = new Buffer();
class Editor { static readonly view = buffer; }
Editor.view.refresh = replacement;
buffer.§refresh();",
            &[0],
        );
    }
}

#[test]
fn a_computed_write_can_reach_the_shared_prototype_through_an_instance() {
    for path in PATHS {
        for write in [
            "first[key].read = other;",
            "Object.assign(first[key], {read: other});",
            "Object.defineProperty(first[key], 'read', {value: other});",
            "Reflect.set(first[key], 'read', other);",
            "const proto = first[key]; proto.read = other;",
            "const proto = Reflect.get(first, key); proto.read = other;",
            "const copy = first; Object.assign(copy[key], {read: other});",
            "for (const copy of [first]) copy[key].read = other;",
            "for (const copy of [new Note()]) copy[key].read = other;",
            "class Box { static item = new Note(); } Box.item[key].read = other;",
            "const { [key]: proto } = first; proto.read = other;",
            "const Type = first.constructor; Type.prototype.read = other;",
            "const prop = 'prototype'; first.constructor[prop].read = other;",
            "new Note()[key].read = other;",
        ] {
            check(
                path,
                &format!(
                    "class Note {{ read() {{}} }}
const first = new Note(), second = new Note(), key = '__proto__';
{write}
first.§read(); second.§read(); new Note().§read();"
                ),
                &[0, 0, 0],
            );
        }
        check(
            path,
            "class Note {
    read() {}
    constructor(key) { Object.assign(this[key], {read: other}); }
}
new Note('__proto__').§read();",
            &[0],
        );
        check(
            path,
            "class Note { read() {} }
const first = new Note(), second = new Note();
const notes = [first], unused = notes[i] || notes[j];
first[key] = other;
notes[0].read = other;
first.§read(); second.§read();",
            &[0, 1],
        );
    }
}

#[test]
fn destructuring_the_constructor_or_prototype_affects_fresh_instances() {
    for path in PATHS {
        for change in [
            "const { constructor } = new Note(); constructor.prototype.read = other;",
            "const { __proto__ } = first; __proto__.read = other;",
            "const { constructor = Fallback } = first; constructor.prototype.read = other;",
            "let constructor; ({ constructor } = first); constructor.prototype.read = other;",
            "for (const { constructor } of [first]) constructor.prototype.read = other;",
        ] {
            check(
                path,
                &format!(
                    "class Note {{ read() {{}} }}
class Book {{ read() {{}} }}
const first = new Note();
{change}
new Note().§read(); new Book().§read();"
                ),
                &[0, 2],
            );
        }
        check(
            path,
            "class Note { read() {} }
const { title, author: constructor, label: __defineSetter__ } = new Note();
const { 0: first, [1]: second } = entries;
new Note().§read();",
            &[1],
        );
    }
}

#[test]
fn parameter_patterns_can_expose_an_instance_without_an_initializer() {
    for path in PATHS {
        for change in [
            "function patch({ constructor }) { constructor.prototype.read = other; } patch(new Note());",
            "const patch = ({ constructor: C }) => C.prototype.read = other; patch(new Note());",
            "try { throw new Note(); } catch ({ __proto__ }) { __proto__.read = other; }",
        ] {
            check(
                path,
                &format!(
                    "class Note {{ read() {{}} }}
{change}
new Note().§read();"
                ),
                &[0],
            );
        }
        check(
            path,
            "class Note { read() {} }
function title({ name: constructor }) { return constructor; }
new Note().§read();",
            &[1],
        );
    }
}

#[test]
fn destructured_accessors_can_be_called_on_another_receiver() {
    for path in PATHS {
        for change in [
            "const { __defineGetter__: get } = Object.prototype; get.call(item, 'read', getter);",
            "const { __defineSetter__ } = {}; __defineSetter__.call(item, 'read', setter);",
            "const { ['__defineGetter__']: get } = {}; get.call(item, 'read', getter);",
            "const { '__define\\x47etter__': get } = {}; get.call(item, 'read', getter);",
            "const key = '__defineGetter__'; const { [key]: get } = {}; get.call(item, 'read', getter);",
            "let get; ({ __defineGetter__: get } = {}); get.call(item, 'read', getter);",
        ] {
            check(
                path,
                &format!(
                    "class Note {{ read() {{}} }}
const item = new Note();
{change}
item.§read();"
                ),
                &[0],
            );
        }
        check(
            path,
            "class Note {
    read() {}
    constructor() {
        const { __defineGetter__: get } = Object.prototype;
        get.call(this, 'read', getter);
    }
}
new Note().§read();",
            &[0],
        );
    }
}

#[test]
fn accessor_definitions_replace_only_the_written_property() {
    for path in PATHS {
        for write in [
            "item.__defineGetter__('choose', () => other);",
            "item['__defineSetter__']('choose', other);",
            "item['__define\\x47etter__']('choose', getter);",
            "Object.prototype.__defineGetter__.call(item, 'choose', getter);",
            "Reflect.apply(Object.prototype.__defineGetter__, item, ['choose', getter]);",
            "Object.prototype.__defineGetter__.bind(item, 'choose')(getter);",
            "Fixture.prototype.__defineGetter__('choose', getter);",
        ] {
            check(
                path,
                &format!(
                    "class Fixture {{
    choose() {{}}
    keep() {{}}
}}
const item = new Fixture();
{write}
item.§choose(); item.§keep();"
                ),
                &[0, 3],
            );
        }
        for accessor in [
            "const set = item.__defineSetter__; set.call(item, 'choose', other);",
            "const get = item.__defineGetter__.bind(item); get('choose', getter);",
        ] {
            check(
                path,
                &format!(
                    "class Fixture {{ choose() {{}} }} const item = new Fixture();
{accessor}
item.§choose();"
                ),
                &[0],
            );
        }
    }
}

// A possible write can only take away an instance jump. In particular it
// must not turn a string passed to an opaque function into a declaration.
fn replacement(path: &str, source: &str, expected: &[u32]) {
    let mut index = Index::default();
    add(&mut index, path, source);
    for incomplete in [false, true] {
        index.incomplete = incomplete;
        let link = index.links(path).last().unwrap();
        let full = index.lookup(path, link.span.line, link.span.columns[0]);
        assert!(
            matches!(link.answer, Answer::NameOnly)
                && matches!(&full, Answer::Matches { badge: Badge::BestMatches, targets, truncated: false }
                if targets.iter().all(|t| t.path == path)
                    && targets.iter().map(|t| t.span.line).eq(expected.iter().copied())),
            "{path} {source}: {:?} {full:?}",
            link.answer
        );
    }
}

#[test]
fn destructured_prototype_readers_expose_the_original_method_to_writes() {
    for path in PATHS {
        for (save, read) in [
            ("const { getPrototypeOf } = Object;", "getPrototypeOf(d)"),
            ("const { getPrototypeOf: proto } = Reflect;", "proto(d)"),
            (
                "const { getPrototypeOf = fallback } = Object;",
                "getPrototypeOf(new Device())",
            ),
            (
                "const { getPrototypeOf: proto = fallback } = globalThis.Object;",
                "proto(d)",
            ),
            (
                "let proto; ({ ['getPrototypeOf']: proto } = Object);",
                "proto(d)",
            ),
            (
                "const { get: read } = globalThis.Reflect;",
                "read(d, '__proto__')",
            ),
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}
const d = new Device();
{save}
{read}.start = () => 'new';
d.start();"
                ),
                &[1, 4],
            );
        }
        check(
            path,
            "class Device { start() {} }
const { getPrototypeOf, get } = helpers;
getPrototypeOf(other).start = replacement;
get(other, '__proto__').start = replacement;
new Device().§start();",
            &[1],
        );
    }
}

#[test]
fn saved_identity_helpers_forward_writes_to_their_target() {
    for path in PATHS {
        for helper in ["seal", "preventExtensions"] {
            for save in [
                format!("const wrap = Object.{helper};"),
                format!("const {{ {helper}: wrap }} = globalThis.Object;"),
            ] {
                replacement(
                    path,
                    &format!(
                        "class Device {{ start() {{}} }}
{save}
wrap(Device.prototype).start = () => 'new';
new Device().start();"
                    ),
                    &[1, 3],
                );
                check(
                    path,
                    &format!(
                        "class Device {{ start() {{}} }}
const d = new Device();
{save}
wrap(d);
wrap.call(null, other).start = replacement;
d.§start();"
                    ),
                    &[1],
                );
            }
        }
    }
}

#[test]
fn typescript_instantiation_keeps_the_writer_and_its_arguments() {
    for path in ["main.ts", "main.tsx"] {
        for (save, name) in [
            ("", "Object.assign"),
            ("const { assign } = Object;", "assign"),
        ] {
            for call in [
                format!("const patch = {name}<Device, Device>; patch"),
                format!("({name}<Device, Device>)"),
            ] {
                replacement(
                    path,
                    &format!(
                        "class Device {{ start() {{}} }}
const d = new Device();
{save}
{call}(d, {{ start() {{}} }});
d.start();"
                    ),
                    &[1, 4],
                );
            }
        }
        check(
            path,
            "class Device { start() {} }
const d = new Device();
const patch = Object.assign<Device, Device>;
patch(other, d);
(helpers.assign<Device, Device>)(d, other);
d.§start();",
            &[1],
        );
    }
}

#[test]
fn possible_accessors_and_deletions_leave_all_64_method_destinations_available() {
    let others = (0..63)
        .map(|i| format!("class Other{i} {{ start() {{}} }}\n"))
        .collect::<String>();
    for path in PATHS {
        for call in [
            "Device.prototype[`configure${id}`]('start');",
            "Device.prototype[`configure${id}`]('start', getter);",
            "Device.prototype[ok ? '__defineSetter__' : 'configure7']('start', getter);",
            "Device.prototype['configure\\x37']('start', getter);",
            "Reflect.deleteProperty(Device.prototype, 'start');",
            "Reflect['deleteProperty'].call(null, Device.prototype, 'start');",
        ] {
            let mut index = Index::default();
            add(&mut index, "a.js", &others);
            add(&mut index, "z.js", "class Worker { start() {} }");
            add(
                &mut index,
                path,
                &format!(
                    "class Device {{ configure7() {{}} }}
const id = 7;
{call}
function run(x) {{ return x.start(); }}"
                ),
            );
            let link = index.links(path).last().unwrap();
            assert!(matches!(link.answer, Answer::NameOnly));
            let full = index.lookup(path, link.span.line, link.span.columns[0]);
            assert!(
                matches!(&full, Answer::Matches { badge: Badge::BestMatches, targets, truncated: false }
                    if targets.iter().map(|t| (t.path, t.span.line, t.kind))
                        .eq((1..=63).map(|line| ("a.js", line, Some(Kind::Method)))
                            .chain([("z.js", 1, Some(Kind::Method))]))),
                "{path} {call}: {full:?}"
            );
        }
    }
}

#[test]
fn saved_assign_in_a_constructor_keeps_both_candidates_in_order() {
    for path in PATHS {
        replacement(
            path,
            "const { assign } = Object;
class Device {
    /** Original device. */
    start() { return 'old'; }
    constructor(overrides) { assign(this, overrides); }
}
new Device({ start() { return 'new'; } }).start();",
            &[4, 7],
        );
        replacement(
            path,
            "class Device { start() {} }
const d = new Device();
const { assign: patch } = Object;
patch(d, { start() {} });
d.start();",
            &[1, 4],
        );
    }
}

#[test]
fn tentative_writes_do_not_add_or_remove_existing_declarations() {
    for path in PATHS {
        // A write forwarded through a saved helper can block a jump.
        // Its target was previously opaque, so don't invent a declaration.
        for (callee, expected) in [
            ("patch", &[1][..]),
            ("(ok ? patch : Object.assign)", &[1, 3]),
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}
const patch = Object.assign;
Object.defineProperty({callee}(Device.prototype, {{}}), 'start', desc);
new Device().start();"
                ),
                expected,
            );
        }
        for change in [
            "const { defineProperty: put } = Object; put(Device.prototype, 'start', desc);",
            "const { set } = Reflect; set({}, 'start', replacement, Device.prototype);",
            "Device.prototype[method]('start', getter);",
            "Device.prototype[`define${key}`]('start', getter);",
            "Reflect.deleteProperty(Device.prototype, 'start');",
            "Object['__define\\x47etter__'].call(Device.prototype, 'start', getter);",
            "Reflect[`${key}`].call(Device.prototype, 'start', getter);",
        ] {
            replacement(
                path,
                &format!("class Device {{ start() {{}} }}\n{change}\nnew Device().start();"),
                &[1],
            );
        }
        for accessor in [
            "'__define\\x47etter__'",
            "`__define\\u{53}etter__`",
            "'__defineGetter__'",
            "'__define\\107etter__'",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}
Device.prototype[{accessor}]('start', getter);
new Device().start();"
                ),
                &[1, 2],
            );
        }
    }
}

#[test]
fn saved_writers_check_their_target_and_key() {
    for path in PATHS {
        for change in [
            "const assign = Object.assign; assign(d, { start: other });",
            "const assign = Object.assign || fallback; assign(d, { start: other });",
            "const put = flag ? other : Reflect.set; put(d, 'start', fn);",
            "const assign = Object.assign; const put = assign; put(d, { start: fn });",
            "let put; put = Object.defineProperty; put(d, 'start', desc);",
            "let put; ({ assign: put } = Object); put(d, { start: fn });",
            "const { assign: put } = Object; put.call(null, d, { start: other });",
            "const { ['assign']: put } = globalThis.Object; put(d, { start: other });",
            "const { defineProperties: put } = Object; put(d, { start: desc });",
            "const { defineProperty: put } = Object; put(d, 'start', desc);",
            "const put = (globalThis.Object['defineProperty']); put(d, 'start', desc);",
            "const { defineProperty } = Reflect; defineProperty(d, 'start', desc);",
            "const { deleteProperty: remove } = Reflect; remove(d, 'start');",
            "const put = ok ? Reflect.defineProperty : Reflect.deleteProperty; put(d, 'start', desc);",
            "const { set } = Reflect; set(d, 'start', other);",
            "const { set: put } = Reflect; put({}, 'start', other, d);",
            "const put = Reflect.set; put.call(null, d, 'start', other);",
            "function patch() { merge(d, { start: other }); } const merge = Object.assign; patch();",
        ] {
            check(
                path,
                &format!(
                    "class Device {{
    start() {{}}
    keep() {{}}
}}
const d = new Device(), otherDevice = new Device();
{change}
d.§start(); d.§keep(); otherDevice.§start();"
                ),
                &[0, 3, 2],
            );
        }
        check(
            path,
            "class Device { start() {} }
const d = new Device();
const { assign } = helpers;
const put = registry.set;
assign(d, patch); put(d, 'start', other);
const { keys } = Object;
keys(d);
function elsewhere() { const { assign } = Object; assign(other, patch); }
function before() { const { set: update } = Reflect; update(other, 'start', fn); }
function between() { const update = helpers.write; update(d, patch); }
function after() { const { assign: update } = Object; update(other, patch); }
d.§start();",
            &[1],
        );
    }
}

#[test]
fn saving_a_write_helper_through_another_expression_can_hide_the_write() {
    for path in PATHS {
        for change in [
            "const put = Object.assign || fallback; put(d, patch);",
            "const put = test ? other : Reflect.set; put(d, 'start', fn);",
            "const put = flag ? Reflect.set : Object.assign; put({}, 'start', fn, d);",
            "const merge = Object.assign; const put = merge; put(d, patch);",
            "const { assign } = Object; const helpers = { assign }; helpers.assign(d, patch);",
            "const { set } = globalThis[ok ? 'Object' : 'Reflect']; set(d, 'start', fn);",
            "const { Object: O } = globalThis; const { assign } = O; assign(d, patch);",
            "const { assign: put = fallback } = Object; put(d, patch);",
            "let put; const another = (put = Object.assign); put(d, patch);",
            "const put = Object.assign.bind(null, d); put(patch);",
            "const { assign } = Object; const bind = assign.bind; bind.call(assign, null, d)(patch);",
            "const put = Function.prototype.call.bind(Object.assign); put(null, d, patch);",
            "const put = Function.prototype.call.bind(Object.prototype.__defineGetter__); put(d, 'start', getter);",
            "const install = ({})[method]; const put = install.bind(d); put('start', getter);",
            "const api = { put: ({})['__define\\x47etter__'] || other }; api.put.call(d, 'start', getter);",
            "const { assign } = Object; assign(Device.prototype, patch);",
            "const { setPrototypeOf: change } = Reflect; change(d, replacement);",
        ] {
            check(
                path,
                &format!(
                    "class Device {{ start() {{}} }}
const d = new Device();
{change}
d.§start();"
                ),
                &[0],
            );
        }
    }
}

#[test]
fn saved_accessors_include_fallbacks_bound_alternatives_and_escaped_keys() {
    for path in PATHS {
        for value in [
            "Object.prototype.__defineGetter__ || function () {}",
            "other ?? Object.prototype.__defineSetter__",
            "test ? Object.prototype.__defineGetter__ : other",
            "test ? other : (0, d.__defineGetter__)",
            "Object.prototype['__define\\x47etter__']",
            "({})['__define\\x47etter__'] || other",
            "({})[method] || other",
            "test && d.__defineGetter__.bind(d)",
            "(d.__defineGetter__ || fallback).bind(d)",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}
const d = new Device();
const install = {value};
install.call(d, 'start', getter);
d.start();"
                ),
                &[1],
            );
        }
        check(
            path,
            "class Device { start() {} }
const d = new Device();
const flag = d.__defineGetter__ ? enabled : disabled;
const get = (d.__defineGetter__, other);
const fallback = d.__defineGetter__ && other;
const theme = colors[`[${id}]`] || {};
d.§start();",
            &[1],
        );
    }
}

#[test]
fn writes_also_count_inside_jsx_expressions() {
    for path in ["main.jsx", "main.tsx"] {
        check(
            path,
            "class Device {
    start() {}
    keep() {}
}
const { assign: patch } = Object;
const d = new Device();
const view = <span>{patch(d, {start: other})}{d.§start()}{d.§keep()}</span>;",
            &[0, 3],
        );
    }
}

#[test]
fn possible_computed_accessors_replace_only_the_selected_key() {
    for path in PATHS {
        for call in [
            "d[method]('start', getter);",
            "(d[method])?.('start', getter);",
            "Device.prototype[method]('start', getter);",
            "Object.prototype[method].call(d, 'start', getter);",
            "Reflect[method].call(d, 'start', getter);",
            "const result = Reflect[method].call(d, 'start', getter);",
            "Reflect.apply(Object.prototype[method], d, ['start', getter]);",
            "Object.prototype[method].bind(d, 'start')(getter);",
            "const f = ({})[method]; const put = f || other; put.call(d, 'start', getter);",
            "let put; put = ({})[method]; put.call(d, 'start', getter);",
            "d[method]('start', ...args);",
        ] {
            check(
                path,
                &format!(
                    "class Device {{
    start() {{}}
    keep() {{}}
}}
const method = '__defineGetter__', d = new Device();
{call}
d.§start(); d.§keep();"
                ),
                &[0, 3],
            );
        }
        replacement(
            path,
            "class Device {
    start() {}
    constructor(method) { this[method]('start', getter); }
}
new Device('__defineGetter__').start();",
            &[2],
        );
        check(
            path,
            "class Device { start() {} }
const d = new Device();
d[method](...args);
d.§start();",
            &[0],
        );
        check(
            path,
            "class Device { start() {} }
const d = new Device();
d['configure']('start', getter);
d[0]('start', getter);
d[method]();
d[method](argument);
d[`configure${id}`]('start');
d[method]('other', getter);
d.§start();",
            &[1],
        );
    }
}

#[test]
fn saved_helpers_check_the_caller_and_the_declaring_file() {
    let caller = "import { Sender } from './wire.js'; new Sender().send();";
    for (key, expected) in [("send", None), ("other", Some("src/wire.js"))] {
        imported_from(
            caller,
            &["src/wire.js"],
            expected,
            &format!(
                "const {{ assign: patch }} = Object;
export class Sender {{
    constructor() {{ patch(this, {{ {key}: replacement }}); }}
    send() {{}}
}}"
            ),
        );
        imported_call(
            &format!(
                "import {{ Sender }} from './wire.js';
const item = new Sender();
item[method]('{key}', getter);
item.send();"
            ),
            &["src/wire.js"],
            expected,
        );
    }
}

#[test]
fn saved_helpers_and_computed_accessors_in_typed_calls() {
    for path in ["main.ts", "main.tsx"] {
        for change in [
            "const { assign } = Object; assign(d, patch);",
            "const put = (Reflect.set as any)!; put(d, 'start', other);",
            "const put = Object.prototype.__defineGetter__ ?? other; put.call(d, 'start', getter);",
            "const key = '__defineSetter__'; (d as any)[key]('start', setter);",
        ] {
            check(
                path,
                &format!(
                    "class Device {{ start() {{}} }}
function update(d: Device) {{ {change} d.§start(); }}"
                ),
                &[0],
            );
        }
    }
}

#[test]
fn class_and_prototype_replacements_cannot_prove_a_method() {
    for path in PATHS {
        for patch in [
            "Printer = Other;",
            "function change() { Printer = Other; }",
            "[Printer] = classes;",
            "Printer.prototype.printLabel = other;",
            "Printer.prototype[k] = other;",
            "Object.assign(Printer.prototype, patch);",
            "delete Printer.prototype.printLabel;",
            "const alias = Printer; alias.prototype.printLabel = other;",
            "const p = Printer.prototype; p.printLabel = other;",
            "const p = Object.assign(Printer.prototype, {}); p.printLabel = other;",
            "const key = 'prototype'; Printer[key].printLabel = other;",
            "const key = 'prototype'; Object.assign(Printer[key], {printLabel() {}});",
            "Object.defineProperty(Printer[key], 'printLabel', descriptor);",
            "Reflect.set(Printer[key], 'printLabel', other);",
            "Reflect.deleteProperty(Printer.prototype, 'printLabel');",
            "const proto = Printer[key]; proto.printLabel = other;",
        ] {
            let source = format!(
                "class Printer {{ printLabel() {{}} }}\n{patch}\nconst item = new Printer();\nitem.§printLabel();\nnew Printer().§printLabel();"
            );
            check(path, &source, &[0, 0]);
        }
        check(
            path,
            "class Printer {
    static printLabel() {}
    printLabel() {}
}
Printer.printLabel = other;
Printer.prototype.unrelated = other;
Object.assign(Printer['other'], {printLabel() {}});
Reflect.deleteProperty(Printer.prototype, 'other');
new Printer().§printLabel();",
            &[3],
        );
    }
}

#[test]
fn a_single_method_spelling_does_not_establish_an_instance() {
    for path in PATHS {
        for member in [
            "static printLabel() {}",
            "get printLabel() { return fn; }",
            "printLabel() {} printLabel() {}",
            "printLabel() {} [key]() {}",
            "printLabel() {} ['printLabel']() {}",
            "printLabel() {} [key] = fn;",
            "printLabel() {} printLabel = fn;",
            "printLabel() {} constructor() { this.printLabel = fn; }",
            "printLabel() {} constructor() { Object.assign(this, overrides); }",
            "printLabel() {} constructor() { if (maybe) return other; }",
            "printLabel() {} constructor() { const alias = this; alias.printLabel = fn; }",
            "printLabel() {} constructor() { const alias = Object(this); alias.printLabel = fn; }",
        ] {
            let source = format!(
                "class Printer {{ {member} }}\nconst item = new Printer();\nitem.§printLabel();\nnew Printer().§printLabel();"
            );
            check(path, &source, &[0, 0]);
        }
        check(
            path,
            "class Printer {
    printLabel() {}
}
class Child extends Printer {}
class Derived extends Base { printLabel() {} }
new Child().§printLabel();
new Derived().§printLabel();
const factory = () => new Printer();
factory().§printLabel();
const ambiguous = flag ? new Printer() : new Other();
ambiguous.§printLabel();
const Alias = class Printer { printLabel() {} };
new Alias().§printLabel();
new unknown.Printer().§printLabel();
function external(item) { item.§printLabel(); }
const box = { value: new Printer() };
box.value.§printLabel();
var legacy = new Printer();
legacy.§printLabel();
const item = new Printer();
item.§printLabel;",
            &[0; 10],
        );
    }
}

#[test]
fn typescript_uncertain_annotations_and_overloads_remain_lists() {
    for path in ["main.ts", "main.tsx"] {
        check(path, "import { Sender } from 'elsewhere';
class Printer {
    printLabel() {}
}
class Other { printLabel() {} }
class Multi {
    printLabel(n: number): string;
    printLabel(n: string): string;
    printLabel(n: any) { return String(n); }
}
type Alias = Printer;
function apply(a: Printer | Other, b: Printer & Other, c: Alias, d: ns.Printer, e: any, f: Sender, g: Multi) {
    a.§printLabel(); b.§printLabel(); c.§printLabel(); d.§printLabel();
    e.§printLabel(); f.§printLabel(); g.§printLabel(3);
}
function generic<Printer>(x: Printer) { x.§printLabel(); }
function change(p: Printer) { p = other; p.§printLabel(); }
function replace(p: Printer) { p.printLabel = other; p.§printLabel(); }
const mixed: Other = new Printer();
mixed.§printLabel();
const cast = getObject() as Printer;
cast.§printLabel();
const p = new Printer();
(p as Other).§printLabel();", &[0;13]);
    }
}

#[test]
fn typed_parameters_can_identify_an_interface_declaration_in_a_module() {
    for path in ["main.ts", "main.tsx"] {
        check(
            path,
            "export interface Transport {
    transmit(): void;
}
class MockTransport { transmit() {} }
function run(wire: Transport) { wire.§transmit(); }
new Transport().§transmit();",
            &[2, 0],
        );
        check(
            path,
            "export interface Transport { transmit(): void; }
export interface Transport { transmit(x: number): void; }
function run(wire: Transport) { wire.§transmit(); }",
            &[0],
        );
    }
}

#[test]
fn a_named_import_needs_a_unique_module_and_a_direct_export_on_this_side() {
    for path in PATHS {
        let mut index = Index::default();
        let source = "import { Sender as Mail } from './remote';
const sender = new Mail();
sender.sendLabel();
new Mail().sendLabel();
function shadow(Mail) { new Mail().sendLabel(); }";
        add(&mut index, path, source);
        add(
            &mut index,
            "other.js",
            "export class Sender { sendLabel() {} }",
        );
        let listed = |index: &Index| {
            assert!(matches!(
                index.lookup(path, 3, 8),
                Answer::Matches {
                    badge: Badge::BestMatches,
                    ..
                }
            ));
            assert!(matches!(
                index
                    .links(path)
                    .find(|l| l.span.line == 3 && l.span.columns[0] == 8)
                    .unwrap()
                    .answer,
                Answer::NameOnly
            ));
        };
        listed(&index);
        add(
            &mut index,
            "remote.js",
            "export class Sender {
    /** Sends a label. */
    sendLabel() {}
}",
        );
        for (line, col) in [(3, 8), (4, 12)] {
            let link = index
                .links(path)
                .find(|l| l.span.line == line && l.span.columns[0] == col)
                .unwrap();
            for answer in [link.answer, index.lookup(path, line, col)] {
                assert!(
                    matches!(&answer, Answer::Jump {badge: Badge::Resolved,target}
                    if target.path == "remote.js" && target.span.line == 3 && target.documentation == Some("Sends a label.")),
                    "{path} {answer:?}"
                );
            }
        }
        assert!(matches!(index.lookup(path, 5, 36), Answer::Matches { .. }));
        index.incomplete = true;
        listed(&index);
        index.incomplete = false;
        add(
            &mut index,
            "remote.ts",
            "export class Sender { sendLabel() {} }",
        );
        listed(&index);
    }
}

#[test]
fn imported_types_follow_the_callers_path_and_snapshot_even_when_the_blob_is_shared() {
    let caller = "import type { Transport } from './remote';
class MockTransport { transmit() {} }
function send(wire: Transport) { wire.transmit(); }
new Transport().transmit();";
    let symbols: std::sync::Arc<_> = Grammar::Typescript
        .symbols(caller, Instant::now() + Duration::from_secs(5))
        .unwrap()
        .into();
    for (owner, expected) in [
        ("interface", "transmit(): void;"),
        ("class", "transmit() {}"),
    ] {
        let mut index = Index::default();
        for folder in ["a", "b"] {
            index.insert(format!("{folder}/main.ts"), symbols.clone(), false);
            let declared = format!(
                "export {owner} Transport {{\n    /** Send {folder}. */\n    {expected}\n}}"
            );
            add(&mut index, &format!("{folder}/remote.ts"), &declared);
        }
        for folder in ["b", "a"] {
            let path = format!("{folder}/main.ts");
            let target = format!("{folder}/remote.ts");
            let doc = format!("Send {folder}.");
            let get = |line| {
                index
                    .links(&path)
                    .find(|l| {
                        l.span.line == line
                            && &caller.lines().nth(line as usize - 1).unwrap()
                                [l.span.columns[0] as usize - 1..l.span.columns[1] as usize]
                                == "transmit"
                    })
                    .unwrap()
            };
            let link = get(3);
            for answer in [index.lookup(&path, 3, link.span.columns[0]), link.answer] {
                assert!(
                    matches!(&answer, Answer::Jump {badge: Badge::Resolved,target: hit}
                    if hit.path == target && hit.signature == Some(expected) && hit.documentation == Some(doc.as_str())),
                    "{path}: {answer:?}"
                );
            }
            assert!(matches!(get(4).answer, Answer::NameOnly));
        }
    }
}

#[test]
fn imported_class_replacements_re_exports_and_unresolved_modules_cannot_supply_a_card() {
    for (import, patch, remote) in [
        (
            "{ Sender }",
            "Sender.prototype.send = other;",
            "export class Sender { send() {} }",
        ),
        (
            "{ Sender }",
            "Object.assign(Sender.prototype, patch);",
            "export class Sender { send() {} }",
        ),
        (
            "{ Sender }",
            "Object.assign(Sender[key], {send: other});",
            "export class Sender { send() {} }",
        ),
        (
            "{ Sender }",
            "const alias = Sender; alias.prototype.send = other;",
            "export class Sender { send() {} }",
        ),
        (
            "{ Sender }",
            "wire.send = other;",
            "export class Sender { send() {} }",
        ),
        (
            "{ Sender }",
            "",
            "export class Sender { send() {} } Sender.prototype.send = other;",
        ),
        (
            "{ Sender }",
            "",
            "export default class Sender { send() {} }",
        ),
        (
            "{ Sender }",
            "",
            "class Sender { send() {} } export { Sender } from './lib';",
        ),
        (
            "{ Sender }",
            "",
            "export class Sender extends Other { send() {} }",
        ),
        ("{ Sender }", "", "export class Sender { static send() {} }"),
        (
            "{ Sender }",
            "",
            "export class Sender {send(n: number): string; send(n: any) { return n; }}",
        ),
        (
            "{ Sender }",
            "",
            "export interface Sender { send(): void; }",
        ),
        ("{ type Sender }", "", "export class Sender { send() {} }"),
        ("Sender", "", "export class Sender { send() {} }"),
    ] {
        let mut index = Index::default();
        let source = format!(
            "import {import} from './remote';\nconst wire = new Sender();\n{patch}\nwire.send();"
        );
        add(&mut index, "main.ts", &source);
        add(&mut index, "remote.ts", remote);
        add(&mut index, "lib.ts", "export class Sender { send() {} }");
        let link = index
            .links("main.ts")
            .find(|l| l.span.line == 4 && l.span.columns[0] == 6)
            .unwrap();
        assert!(
            matches!(link.answer, Answer::NameOnly),
            "{source} {remote}: {:?}",
            link.answer
        );
        assert!(matches!(
            index.lookup("main.ts", 4, 6),
            Answer::Matches {
                badge: Badge::BestMatches,
                ..
            }
        ));
    }
}

#[test]
fn aliases_and_replaced_prototypes_rule_out_the_original_method() {
    for path in PATHS {
        for replacement in [
            "const copy = cond ? item : other; copy.printLabel = other;",
            "const copy = item || other; copy.printLabel = other;",
            "const target = cond ? Printer.prototype : other; target.printLabel = other;",
            "Printer.prototype = other;",
            "Object.assign(Printer, {prototype: other});",
            "Object.defineProperty(Printer, 'prototype', descriptor);",
            "Object.assign(item, {['__proto__']: other});",
        ] {
            let source = format!(
                "class Printer {{ printLabel() {{}} }}\nconst item = new Printer();\n{replacement}\nitem.§printLabel();"
            );
            check(path, &source, &[0]);
        }
    }
}

#[test]
fn typescript_signatures_must_declare_a_single_concrete_name() {
    for member in [
        "interface Printer { printLabel?(): void; }",
        "interface Printer { printLabel(): void; [key](): void; }",
        "interface Printer { printLabel(): void; ['printLabel'](): void; }",
        "interface Printer extends Base { printLabel(): void; }",
        "interface Printer { printLabel(): void; printLabel(n: number): void; }",
        "class Printer { ['printLabel'](x: number): void; printLabel() {} }",
        "class Printer { constructor(private printLabel: any) {} printLabel() {} }",
    ] {
        let source =
            format!("export {member}\nfunction run(item: Printer) {{ item.§printLabel(); }}");
        check("main.ts", &source, &[0]);
    }
}

#[test]
fn repeated_parameter_names_keep_their_own_scope_and_target() {
    let mut src =
        String::from("class Early { go() {} }\nclass Late { go() {} }\nconst x = new Early();\n");
    for i in 0..1000 {
        src.push_str(&format!(
            "function f{i}(x: Late) {{ x.go(); {{ const x = new Early(); x.go(); }} x.go(); }}\n"
        ));
    }
    src.push_str("x.go();\n");
    let mut index = Index::default();
    add(&mut index, "main.ts", &src);
    let mut calls = Vec::new();
    for link in index.links("main.ts").filter(|l| l.span.line > 3) {
        if let Answer::Jump { target, .. } = link.answer {
            if target.kind == Some(Kind::Method) {
                calls.push(target.span.line);
            } else if target.kind == Some(Kind::Parameter) {
                assert_eq!(target.span.line, link.span.line);
            }
        }
    }
    assert_eq!(calls.len(), 3001);
    assert!(
        calls[..3000]
            .chunks_exact(3)
            .all(|group| group == [2, 1, 2])
    );
    assert_eq!(calls[3000], 1);
}

// Each caller ends with a send() call. The files all export the same name.
fn imported_call(source: &str, files: &[&str], expected: Option<&str>) {
    imported_from(source, files, expected, "export class Sender { send() {} }");
}

fn imported_from(source: &str, files: &[&str], expected: Option<&str>, module: &str) {
    let path = "src/main.ts";
    let mut index = Index::default();
    add(&mut index, path, source);
    for file in files {
        add(&mut index, file, module);
    }
    let link = index.links(path).last().unwrap();
    let full = index.lookup(path, link.span.line, link.span.columns[0]);
    if let Some(dest) = expected {
        for answer in [link.answer, full] {
            assert!(
                matches!(&answer, Answer::Jump { badge: Badge::Resolved, target }
                    if target.path == dest && target.kind == Some(Kind::Method)),
                "{source} {files:?}: {answer:?}"
            );
        }
    } else {
        assert!(
            matches!(link.answer, Answer::NameOnly)
                && matches!(&full, Answer::Matches { badge: Badge::BestMatches, targets, .. } if !targets.is_empty()),
            "{source} {files:?}: {:?} {full:?}",
            link.answer
        );
    }
}

#[test]
fn ambiguous_module_paths_and_duplicate_import_aliases_fall_back() {
    for (clause, module, other, patch) in [
        ("Sender", "./remote", "remote/index.js", ""),
        ("Sender", "./remote.js", "remote.ts", ""),
        ("Sender", "./remote.js", "remote.jsx", ""),
        ("Sender", "./remote/", "unrelated.ts", ""),
        (
            "Sender, Sender as Alternate",
            "./remote",
            "unrelated.ts",
            "Alternate.prototype.send = other;",
        ),
    ] {
        let source =
            format!("import {{ {clause} }} from '{module}';\n{patch}\nnew Sender().send();");
        imported_call(&source, &["src/remote.js", &format!("src/{other}")], None);
    }
}

#[test]
fn explicit_javascript_imports_require_one_source_and_no_competing_declarations() {
    for (ext, alternatives) in [
        ("js", &["ts", "tsx", "d.ts"][..]),
        ("jsx", &["tsx", "ts", "d.ts"]),
        ("mjs", &["mts", "d.mts"]),
        ("cjs", &["cts", "d.cts"]),
    ] {
        let source = format!(
            "import {{ Sender }} from './wire.{ext}';\nfunction run(s: Sender) {{ s.send(); }}"
        );
        let file = format!("src/wire.{ext}");
        imported_call(&source, &[&file], Some(&file));
        for alt in alternatives {
            imported_call(&source, &[&file, &format!("src/wire.{alt}")], None);
        }
    }
    for ext in ["mjs", "cjs", "mts", "cts", "d.ts", "d.mts", "d.cts"] {
        imported_call(
            "import { Sender } from './wire'; new Sender().send();",
            &[&format!("src/wire.{ext}")],
            None,
        );
    }
    for ext in ["d.ts", "d.mts", "d.cts"] {
        imported_call(
            &format!("import {{ Sender }} from './wire.{ext}'; new Sender().send();"),
            &[&format!("src/wire.{ext}")],
            None,
        );
    }
}

#[test]
fn equivalent_relative_imports_can_write_through_either_alias() {
    for module in [
        "././wire.js",
        "./wire",
        "../src/wire.js",
        "./sub/../wire.js",
    ] {
        let source = format!(
            "import {{ Sender }} from './wire.js';
import {{ Sender as Backup }} from '{module}';
Backup.prototype.send = replacement;
new Sender().send();"
        );
        imported_call(&source, &["src/wire.js"], None);
    }
    imported_call(
        "import { /* same class */ Sender as Backup } from '././wire.js';
import { Sender } from './wire.js';
Backup.prototype.send = replacement;
new Sender().send();",
        &["src/wire.js"],
        None,
    );
    imported_call(
        "import { Sender as Backup } from './wire.js';
import { Sender } from './wire';
Backup.prototype.send = replacement;
new Sender().send();",
        &["src/wire.ts"],
        None,
    );
    imported_call(
        "import { Sender } from './wire.js';
import { Sender as Backup } from '../wire.js';
Backup.prototype.send = replacement;
new Sender().send();",
        &["src/wire.js", "wire.js"],
        Some("src/wire.js"),
    );
}

#[test]
fn possible_module_names_can_rule_out_a_jump_without_proving_one() {
    for (file, alias) in [
        ("ui.widget.js", "./ui.widget"),
        ("model/index.js", "./model"),
        ("model/index.js", "./model/"),
        ("model/index.ts", "./model/."),
        ("model/index.cjs", "./model"),
        ("ui.widget.mjs", "./ui.widget"),
        ("café.js", "./cafe\u{301}.js"),
        ("machine.js", "./Machine.js"),
        ("machine.js", "./machine.js\t"),
        ("machine.js", "./mach%69ne.js"),
        ("machine.js", "./mach\\x69ne.js"),
    ] {
        let source = format!(
            "import {{ Sender }} from './{file}';
import {{ Sender as Copy }} from '{alias}';
Copy.prototype.send = other;
new Sender().send();"
        );
        imported_call(&source, &[&format!("src/{file}")], None);
    }
    imported_call(
        "import { Sender } from './my%20file.js'; new Sender().send();",
        &["src/my file.js", "src/my%20file.js"],
        None,
    );
}

#[test]
fn writes_through_alternate_exports_and_self_imports_prevent_jumps() {
    for (names, extra) in [
        ("Copy, { Sender }", "export default Sender;"),
        ("{ Sender, Backup as Copy }", "export { Sender as Backup };"),
        ("{ Sender, 'Sender' as Copy }", ""),
        (
            "{ Sender, 'other name' as Copy }",
            "export { Sender as 'other name' };",
        ),
    ] {
        let caller = format!(
            "import {names} from './wire.js';
Copy.prototype.send = other;
new Sender().send();"
        );
        imported_from(
            &caller,
            &["src/wire.js"],
            None,
            &format!("export class Sender {{ send() {{}} }} {extra}"),
        );
    }
    for namespace in [
        "import * as ns from './wire.js'; const Copy = ns.Sender;",
        "const Copy = require('./wire.js').Sender;",
        "const Copy = (await import('./wire.js')).Sender;",
    ] {
        imported_call(
            &format!(
                "import {{ Sender }} from './wire.js';
{namespace}
Copy.prototype.send = other;
new Sender().send();"
            ),
            &["src/wire.js"],
            None,
        );
    }
    imported_from(
        "import Copy, { Sender } from './wire.js'; new Sender().send();",
        &["src/wire.js"],
        Some("src/wire.js"),
        "export class Sender { send() {} } export default Sender;",
    );
    check(
        "main.js",
        "export class Sender { send() {} }
import { Sender as Copy } from './main.js';
Copy.prototype.send = other;
new Sender().§send();",
        &[0],
    );
    imported_from(
        "import { Sender } from './wire.js'; new Sender().send();",
        &["src/wire.js"],
        None,
        "export class Sender { send() {} }
import { Sender as Copy } from './wire.js';
Copy.prototype.send = other;",
    );
}

#[test]
fn grouping_does_not_hide_direct_eval() {
    for path in PATHS {
        check(
            path,
            "class Note { read() {} }
const item = new Note();
((/* direct */ eval))('item.read = other');
item.§read();",
            &[0],
        );
    }
}

// A namespace can expose the imported class. Keep the replacement first,
// followed by the original declaration, just as for a plain require().
fn namespace_replacement(path: &str, load: &str) {
    let source = |load: &str| {
        format!(
            "import {{ Sender }} from './wire';
{load}
const Copy = ns.Sender;
Copy.prototype.send = () => 'new';
new Sender().send();"
        )
    };
    let mut index = Index::default();
    add(&mut index, path, &source(load));
    add(&mut index, "wire.js", "export class Sender { send() {} }");
    let link = index.links(path).last().unwrap();
    assert!(
        matches!(link.answer, Answer::NameOnly),
        "{load}: {:?}",
        link.answer
    );
    let full = index.lookup(path, link.span.line, link.span.columns[0]);
    assert!(
        matches!(&full, Answer::Matches { badge: Badge::BestMatches, targets, .. }
            if targets.iter().map(|t| (t.path, t.span.line)).eq([(path, 4), ("wire.js", 1)])),
        "{load}: {full:?}"
    );
    imported_call(
        &source(&load.replace("wire", "other")),
        &["src/wire.js", "src/other.js"],
        Some("src/wire.js"),
    );
}

#[test]
fn grouping_does_not_hide_literal_namespace_loads() {
    for path in PATHS {
        for load in [
            "const ns = await import((('./wire')));",
            "const ns = (require)('./wire');",
            "const ns = require((/* source */ './wire'));",
            "const ns = ((require))((`./wire`));",
        ] {
            namespace_replacement(path, load);
        }
    }
}

#[test]
fn typescript_import_assignments_expose_the_same_namespace() {
    for path in ["main.ts", "main.tsx"] {
        namespace_replacement(path, "import ns = require('./wire');");
        namespace_replacement(path, "import ns = require('././wire.js');");
    }
}

#[test]
fn writes_through_an_imported_instance_can_change_the_class_prototype() {
    for write in [
        "const first = new Sender(); Object.assign(first[key], {send: other});",
        "function patch(first: Sender) { first[key].send = other; }",
        "for (const copy of [Sender.prototype]) copy.send = other;",
    ] {
        imported_call(
            &format!("import {{ Sender }} from './wire.js'; {write} new Sender().send();"),
            &["src/wire.js"],
            None,
        );
    }
}

#[test]
fn ordinary_typescript_instance_fields_do_not_hide_other_methods() {
    for path in ["main.ts", "main.tsx"] {
        check(
            path,
            "interface Printable { printLabel(): void; }
class Printer implements Printable {
    constructor(private readonly width: number) {}
    printLabel() {}
}
const p = new Printer(80);
p.§printLabel();
function send(p: Printer) { p.§printLabel(); }",
            &[4, 4],
        );
    }
}

#[test]
fn jsx_and_tsx_bindings_are_preserved_inside_markup() {
    for path in ["main.jsx", "main.tsx"] {
        check(
            path,
            "class Printer {
    printLabel() { return 'proof'; }
}
const printer = new Printer();
const view = <div>{printer.§printLabel()}{new Printer().§printLabel()}</div>;
const render = (printer) => <div>{printer.§printLabel()}</div>;",
            &[2, 2, 0],
        );
    }
}

// The only project declaration of toLowerCase can be a library interface
// unrelated to the string receiver, as in VS Code's textModelSearch.ts.
#[test]
fn string_conversion_keeps_its_singleton_list_and_builtin_names_still_work() {
    let mut index = Index::default();
    add(
        &mut index,
        "lazy.js.d.ts",
        "interface StringLikeSequence { toLowerCase(): string; }",
    );
    add(
        &mut index,
        "search.ts",
        "class Searcher { next() {} }
function scan(text: string, searcher: Searcher) {
    searcher.next();
    text.toLowerCase();
    Math.max(1, 2);
}",
    );
    let answer = |line, col| {
        index
            .links("search.ts")
            .find(|l| l.span.line == line && l.span.columns[0] == col)
            .unwrap()
            .answer
    };
    assert!(matches!(
        answer(3, 14),
        Answer::Jump {
            badge: Badge::Scoped,
            ..
        }
    ));
    assert!(matches!(answer(4, 10), Answer::NameOnly));
    assert!(
        matches!(index.lookup("search.ts",4,10),Answer::Matches{badge:Badge::BestMatches,targets,..}
        if targets.len()==1 && targets[0].path=="lazy.js.d.ts")
    );
    assert!(matches!(
        answer(5, 5),
        Answer::Outside {
            reference: Some("js.Math"),
            ..
        }
    ));
}

#[test]
fn super_writes_change_the_enclosing_receiver_without_declaring_a_member() {
    for path in PATHS {
        for change in [
            "super.start = () => 'new'",
            "super['start'] = fn",
            "super[key] = fn",
            "super.__defineGetter__('start', getter)",
            "super[method]('start', getter)",
            "(() => { [super.start] = values; })()",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}}\nconstructor() {{ {change}; }} }}\nnew Device().start();"
                ),
                &[1],
            );
        }
        check(
            path,
            "class Device {
    start() {}
    constructor() { super.other = fn; }
    static replace() { super.start = fn; }
}
new Device().§start();",
            &[2],
        );
    }
}

#[test]
fn computed_prototype_helpers_can_change_a_different_instance() {
    for path in PATHS {
        for call in [
            "Object[ok ? 'setPrototypeOf' : 'seal'](d, { start(){} })",
            "Reflect[ok ? 'setPrototypeOf' : 'ownKeys'](d, { start(){} })",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\n{call};\nd.start();"
                ),
                &[1, 3],
            );
        }
        for reader in [
            "Object[ok ? 'getPrototypeOf' : 'keys'](TARGET)",
            "Reflect[ok ? 'ownKeys' : 'getPrototypeOf'](TARGET)",
            "(ok ? {} : Reflect).get(TARGET, '__proto__')",
            "Object[key](TARGET)",
            "Reflect[key](TARGET)",
            "Reflect[key](TARGET, '__proto__')",
            "globalThis.Reflect[key].call(null, TARGET)",
            "Reflect.apply(Object[key], null, [TARGET])",
            "(0, Object[key])(TARGET)",
        ] {
            for (target, other) in [("d", "new Device()"), ("new Device()", "d")] {
                let call = reader.replace("TARGET", target);
                replacement(
                    path,
                    &format!(
                        "class Device {{ start() {{}} }}\nconst d = new Device();\n{call}.start = () => 'new';\n{other}.start();"
                    ),
                    &[1, 3],
                );
            }
        }
        check(
            path,
            "class Device { start() {} }
const d = new Device();
Object[ok ? 'keys' : 'values'](d);
helpers[key](other).start = fn;
d.§start();",
            &[1],
        );
    }
}

#[test]
fn writers_survive_calls_that_return_their_target() {
    for path in PATHS {
        for value in [
            "Object.freeze(Object.assign)",
            "Object(Object.assign)",
            "new Object(Object.assign)",
            "Object.seal(put)",
            "Object.assign(Object.preventExtensions(put), {})",
            "Object.freeze.call(null, put)",
            "Reflect.apply(wrap, null, [put])",
            "Object.freeze(...[ok ? other : put])",
            "Object.freeze(put.bind(null))",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\nconst {{assign: put, freeze: wrap}} = Object;\nconst patch = {value};\npatch(d, {{start(){{}}}});\nd.start();"
                ),
                &[1, 5],
            );
        }
        for (value, call) in [
            (
                "Object.freeze(Object.prototype.__defineGetter__)",
                "patch.call(d, 'start', getter)",
            ),
            ("Object.seal(({})[key])", "patch.call(d, 'start', getter)"),
            (
                "Object.freeze(Reflect.defineProperty)",
                "patch(d, 'start', desc)",
            ),
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\nconst patch = {value};\n{call};\nd.start();"
                ),
                &[1],
            );
        }
        check(
            path,
            "class Device { start() {} }
const d = new Device();
const patch = Object.freeze(Object.assign);
patch(other, { start(){} });
patch(d, { end(){} });
const unrelated = Object.seal(helpers.assign);
unrelated(d, other);
d.§start();",
            &[1],
        );
    }
}

#[test]
fn computed_accessors_can_escape_through_containers() {
    for path in PATHS {
        check(
            path,
            "class Device { start() {} }
function copy(dst, src, i) { dst[i] = src[i]; }
new Device().§start();",
            &[1],
        );
        for change in [
            "const api = {install: ({})[key]}; api.install",
            "const install = ({})[key]; const api = {install}; api.install",
            "const api = [({})[key]]; api[0]",
            "const {install} = {install: ({})[key]}; install",
            "const f = ({})[key]; const api = Array.of(f); api[0]",
            "const api = {install: Object.freeze(({})[key])}; api.install",
            "class Box { static install = ({})[key]; } Box.install",
            "const api = {}; api.install = ({})[key]; api.install",
            "const f = ({})[key]; const api = [f]; api[0]",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device(), key = '__defineGetter__';\n{change}.call(d, 'start', getter);\nd.start();"
                ),
                &[1],
            );
        }
        check(
            path,
            "class Device { start() {} }
const d = new Device();
const api = {install: helpers['configure'], first: values[0]};
api.install.call(d, 'start', getter);
d.§start();",
            &[1],
        );
    }
}

#[test]
fn a_returned_or_copied_writer_can_be_invoked_with_an_explicit_receiver() {
    for path in PATHS {
        for call in [
            "const api = [({})[key]]; Reflect.apply(api[0], d, ['start', getter])",
            "const api = {f:({})[key]}; api.f.bind(d)('start', getter)",
            "Object.freeze(Object.assign)(d, patch)",
            "new Object(Object.assign)(d, patch)",
            "Object.freeze(({})[key]).call(d, 'start', getter)",
            "Reflect.apply(Object.seal(Reflect.set), null, [d, 'start', fn])",
            "Object.freeze(Object.prototype.__defineGetter__).call(d, 'start', getter)",
            "d.install = ({})[key]; d.install('start', getter)",
            "const api = [({})[key]]; api[0][ok ? 'call' : 'bind'](d, 'start', getter)",
            "const api = [({})[key]]; api[0][invoke](d, 'start', getter)",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\n{call};\nd.start();"
                ),
                &[1],
            );
        }
    }
}

#[test]
fn wrapper_expressions_inside_markup_and_type_arguments_keep_the_write() {
    for path in ["main.ts", "main.tsx"] {
        replacement(
            path,
            "class Device { start() {} }
const d = new Device();
const write = Object.freeze((Object.assign<Device, Device>)!);
write(d, { start() {} });
d.start();",
            &[1, 4],
        );
    }
    for path in ["main.jsx", "main.tsx"] {
        replacement(
            path,
            "class Device { start() {} }
const d = new Device();
const view = <span>{Object.freeze(Object.assign)(d, { start() {} })}</span>;
d.start();",
            &[1, 3],
        );
    }
}

#[test]
fn prototype_setters_on_this_can_replace_any_instance_method() {
    for path in PATHS {
        for write in [
            "Reflect.set(this, '__proto__', replacement)",
            "Reflect.set({}, '__proto__', replacement, this)",
            "const put = Reflect.set; put.call(null, this, '__proto__', replacement)",
            "Object.assign(this, {['__proto__']: replacement})",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{\n start() {{}}\n constructor() {{ const replacement = {{ start() {{}} }}; {write}; }}\n}}\nnew Device().start();"
                ),
                &[2, 3],
            );
        }
    }
}

#[test]
fn builtins_can_install_a_computed_accessor_as_an_instance_method() {
    for path in PATHS {
        for write in [
            "Object.assign(d, {install: ({})[key]})",
            "const put = Object.assign; put(d, {...{install}})",
            "Reflect.defineProperty(d, 'install', {value: install})",
            "Object.assign(Device.prototype, {install})",
            "Object.defineProperty(d, 'install', {value: install})",
            "Object.defineProperties(d, {install: {value: ({})[key]}})",
            "Reflect.set(d, 'install', install)",
            "Reflect.set({}, 'install', Object.freeze(install), d)",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device(), key = '__defineGetter__', install = ({{}})[key];\n{write}; d.install('start', getter);\nd.start();"
                ),
                &[1],
            );
        }
        replacement(
            path,
            "class Device { start() {}\n constructor() { Object.assign(this, {install: ({})[key]}); this.install('start', getter); } }\nnew Device().start();",
            &[1],
        );
        check(
            path,
            "class Device { start() {} }\nconst d = new Device(); Object.assign(d, {install: helpers['configure']}); Reflect.set(d, 'other', a[0]);
Object.assign(d, {options: {theme: themes[key]}});
Reflect.set(d, 'options', {theme: themes[key]});
Object.assign(other, {install: ({})[key]});
d.§start();",
            &[1],
        );
    }
}

#[test]
fn invocation_helpers_preserve_the_receiver_without_inventing_declarations() {
    for path in PATHS {
        for invoke in [
            "const {apply} = Reflect; apply",
            "const invoke = Reflect.apply; invoke",
            "const k = 'apply'; Reflect[k]",
            "const {apply: invoke} = Object(Reflect); invoke",
            "const invoke = Object.freeze(Reflect.apply); invoke",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\n{invoke}(Object.prototype.__defineGetter__, d, ['start', getter]);\nd.start();"
                ),
                &[1],
            );
        }
        for call in [
            "Object.assign[k](null, d, {start(){}})",
            "const patch = Object.assign; patch[k](null, [d, {start(){}}])",
            "Object.assign[k](null, d)({start(){}})",
            "const patch = Object.assign[k](null, d); patch({start(){}})",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\n{call};\nd.start();"
                ),
                &[1, 3],
            );
        }
        check(
            path,
            "class Device { start() {} }\nconst d = new Device(); const {apply} = Reflect; apply(Object.prototype.__defineGetter__, d, ['other', getter]); d.§start();",
            &[1],
        );
    }
}

#[test]
fn identity_calls_preserve_builtin_owners_of_direct_and_saved_helpers() {
    for path in PATHS {
        for invoke in [
            "Object(Object).assign",
            "Object.freeze(Object).assign",
            "Object.assign(Object, {}).assign",
            "const seal = Object.seal; seal(Object).assign",
            "const patch = Object(Object).assign; patch",
            "const {assign: patch} = Object(Object); patch",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\n{invoke}(d, {{start(){{}}}});\nd.start();"
                ),
                &[1, 3],
            );
        }
        replacement(
            path,
            "class Device { start() {} }\nconst d = new Device(); Object(Reflect).set(d, 'start', fn); d.start();",
            &[1],
        );
        check(
            path,
            "class Device { start() {} }\nconst d = new Device(); Object(Object).assign(other, {start(){}}); Object(Reflect).set(d, 'end', fn);
const {assign: patch} = Object(Object);
patch(d, {end(){}});
d.§start();",
            &[1],
        );
    }
}

#[test]
fn wrapped_reflect_get_can_expose_a_shared_prototype() {
    for path in PATHS {
        for read in [
            "Object(Reflect).get(d, '__proto__')",
            "Object.freeze(globalThis.Reflect)['get'](new Device(), '__proto__')",
            "const read = Object(ok ? other : Reflect).get; read(d, '__proto__')",
            "Object.seal(Object(...args, Reflect)).get(d, '__proto__')",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\n{read}.start = () => 1;\nd.start();"
                ),
                &[1, 3],
            );
        }
        check(
            path,
            "class Device { start() {} }\nObject(cache).get(key); new Device().§start();",
            &[1],
        );
    }
}

fn possible_installation(path: &str, write: &str) {
    let body = format!("{write}; d.install('start', getter);\nd.start();");
    replacement(
        path,
        &format!("class Device {{ start() {{}} }}\nconst d = new Device();\n{body}"),
        &[1],
    );
    if path.ends_with(".ts") || path.ends_with(".tsx") {
        replacement(
            path,
            &format!("class Device {{ start() {{}} }}\nfunction run(d: Device) {{ {body} }}"),
            &[1],
        );
    }
}

#[test]
fn comments_before_spread_operands_preserve_installed_accessors() {
    for path in PATHS {
        for write in [
            "Object.assign(d, {... /* note */ {install: ({})[key]}})",
            "Object.defineProperty(d, 'install', {... /* note */ {value: ({})[key]}})",
            "Object.defineProperties(d, {... /* a */ {install: {... /* b */ {value: ({})[key]}}}})",
        ] {
            possible_installation(path, write);
        }
    }
}

#[test]
fn unknown_spreads_can_leave_a_visible_accessor_in_the_value_slot() {
    for path in PATHS {
        for write in [
            "Object.defineProperty(...args, d, 'install', {value: ({})[key]})",
            "Reflect.defineProperty(d, 'install', ...args, {value: ({})[key]})",
            "Object.defineProperties(...args, d, {install: {value: ({})[key]}})",
            "Reflect.set(d, 'install', ...args, ({})[key])",
            "Reflect.set(d, ...keys, ...args, ({})[key])",
            "Reflect.set(...args, ({})[key], d)",
        ] {
            possible_installation(path, write);
        }
        check(
            path,
            "class Device { start() {} }
const d = new Device();
Object.defineProperty(d, 'other', ...args, {value: 1}, {value: ({})[key]});
Reflect.set(d, 'other', ...args, 1, ({})[key]);
d.§start();",
            &[1],
        );
    }
}

#[test]
fn static_blocks_keep_member_replacements_visible_outside_the_class() {
    for path in PATHS {
        for write in [
            "d.start = () => 1;",
            "if (d) { d.start = () => 1; }",
            "Device.prototype.start = () => 1;",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\nclass Init {{ static {{ {write} }} }}\nd.start();"
                ),
                &[1, 3],
            );
        }
        for write in [
            "d['start'] = () => 1;",
            "Object.defineProperty(d, 'start', {value: () => 1});",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\nclass Init {{ static {{ {write} }} }}\nd.start();"
                ),
                &[1],
            );
        }
    }
}

#[test]
fn implicit_arguments_can_shadow_a_receiver_or_constructor() {
    for path in PATHS {
        for body in [
            "function f() { arguments.toString(); }",
            "[1].map(function () { return arguments.toString(); });",
            "function* f() { yield (() => arguments.toString())(); }",
            "const obj = { f() { arguments.toString(); } };",
            "function f(x = arguments.toString()) {}",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ toString() {{}} }}\nconst arguments = new Device();\n{body}"
                ),
                &[1],
            );
        }
        for body in [
            "new arguments().start()",
            "const d = new arguments(); d.start()",
        ] {
            replacement(
                path,
                &format!("class arguments {{ start() {{}} }}\nfunction f() {{ {body}; }}"),
                &[1],
            );
        }
        check(
            path,
            "class Device { toString() {} }
const arguments = new Device();
const read = () => arguments.§toString();",
            &[1],
        );
    }
}

#[test]
fn indirect_global_qualifiers_preserve_the_original_candidates() {
    for path in PATHS {
        for write in [
            r#"const k = "Object"; globalThis[k].assign(d, {start: () => 1})"#,
            r#"globalThis["Obj\x65ct"].assign(d, {start: () => 1})"#,
            "Object(globalThis).Object.assign(d, {start: () => 1})",
            "Object.freeze(window)[k].assign(d, {start: () => 1})",
            "globalThis?.[k]?.['assign']?.(d, {start: () => 1})",
            "new Object(self).Object.assign.call(null, d, {start: () => 1})",
            "const put = self[k].assign; put(d, {start: () => 1})",
            "const {assign} = global[k]; assign(d, {start: () => 1})",
            "globalThis[k].get(d, '__proto__').start = () => 1",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\n{write};\nd.start();"
                ),
                &[1, 3],
            );
        }
        for write in [
            "globalThis[k].set(d, 'start', other)",
            "Object(globalThis).Reflect.set({}, 'start', other, d)",
            "window[k].defineProperty(d, 'start', desc)",
            "self[k].deleteProperty(d, 'start')",
            "global[k].apply(Object.assign, null, [d, patch])",
            "Object(globalThis)[k].set.apply(null, [d, 'start', other])",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\n{write};\nd.start();"
                ),
                &[1],
            );
        }
        check(
            path,
            "class Device { start() {} }
const d = new Device();
globalThis[k].assign(other, {start: fn});
Object(window).Reflect.set(d, 'end', fn);
d.§start();",
            &[1],
        );
    }
    for path in ["main.ts", "main.tsx"] {
        replacement(
            path,
            "class Device { start() {} }
function run(d: Device) {
    (globalThis as any)[key]!.assign(d, {start() {}});
    d.start();
}",
            &[1, 3],
        );
    }
    for path in ["main.jsx", "main.tsx"] {
        replacement(
            path,
            "class Device { start() {} }
const d = new Device();
const view = <span>{globalThis[key].assign(d, {start() {}})}</span>;
d.start();",
            &[1, 3],
        );
    }
}

#[test]
fn inline_descriptor_builders_preserve_possible_accessors() {
    for path in PATHS {
        for descriptor in [
            "Object.assign({}, {value: ({})[key]})",
            "Object.create({value: ({})[key]})",
            "Object.create(null, {value: {value: ({})[key]}})",
            "Object.defineProperty({}, 'value', {value: ({})[key]})",
            "Object.defineProperties({}, {value: {value: ({})[key]}})",
            "{__proto__: {value: ({})[key]}}",
            "{'__proto__': {value: ({})[key]}}",
        ] {
            possible_installation(
                path,
                &format!("Object.defineProperty(d, 'install', {descriptor})"),
            );
            possible_installation(
                path,
                &format!("Object.defineProperties(d, {{install: {descriptor}}})"),
            );
        }
        for write in [
            "const put = Object.assign; Reflect.defineProperty(d, 'install', put({}, {value: ({})[key]}))",
            "Object.defineProperties(d, Object.assign({}, {install: {value: ({})[key]}}))",
            "Object.defineProperty(d, 'install', Object.freeze(Object.assign.apply(null, [{}, {value: ({})[key]}])))",
        ] {
            possible_installation(path, write);
        }
        check(
            path,
            "class Device { start() {} }
const d = new Device();
Object.defineProperty(d, 'install', Object.assign({}, {value: helpers.configure}));
Object.defineProperties(d, {options: {value: {theme: themes[key]}}});
d.§start();",
            &[1],
        );
    }
}

#[test]
fn static_block_functions_remain_candidates_for_member_calls() {
    for path in PATHS {
        for (write, expected) in [
            ("d.start = start", &[1, 4][..]),
            ("Object.assign(d, {start})", &[1, 4]),
            ("if (d) { d.start = start; }", &[1, 4]),
            ("Device.prototype.start = start", &[1, 4, 5]),
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}
const d = new Device();
class Init {{ static {{
    function start() {{ return 1; }}
    {write};
}} }}
d.start();"
                ),
                expected,
            );
        }
        let mut index = Index::default();
        add(
            &mut index,
            path,
            "function start() {}
class Init { static { function start() {}
start(); } }
start();",
        );
        for (line, dest) in [(3, 2), (4, 1)] {
            assert!(
                matches!(index.lookup(path, line, 1), Answer::Jump {badge: Badge::Scoped, target} if target.span.line == dest)
            );
        }
    }
}

#[test]
fn global_object_calls_forward_member_writes() {
    for path in PATHS {
        for write in [
            r#"const k = "Object"; globalThis[k](d).start = () => 1"#,
            r#"globalThis["Obj\x65ct"](d).start = () => 1"#,
            "Object(globalThis).Object(d).start = () => 1",
            "new globalThis[k](d).start = () => 1",
            "globalThis[k](Device.prototype).start = () => 1",
            "globalThis.globalThis.Object.assign(d, {start: () => 1})",
            "this.Object.assign(d, {start: () => 1})",
            "window.self[k]?.call(null, d).start = () => 1",
            "globalThis[k].apply(null, [d]).start = () => 1",
            "globalThis[k].bind(null, d)().start = () => 1",
            "Reflect.apply(globalThis[k], null, [d]).start = () => 1",
            "globalThis[k](globalThis)[key].assign(d, {start: () => 1})",
            "globalThis[alias].Object(d).start = () => 1",
            "new (globalThis[k].bind(null, d))().start = () => 1",
            "new (Object(globalThis[k]))(d).start = () => 1",
            r"globalThis.Obj\u0065ct.assign(d, {start: () => 1})",
            "globalThis[(ok ? 'Object' : 'other')](d).start = () => 1",
            "Object.assign((ok ? this : globalThis)[k](d), {start: () => 1})",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\n{write};\nd.start();"
                ),
                &[1, 3],
            );
        }
        // Escaped identifiers already inhibit inference for a binding.
        // A call on this also needs the write on the enclosing class.
        replacement(
            path,
            r"class Device {
    start() {}
    run() {
        globalThis.Obj\u0065ct.assign(this, {start: () => 1});
        this.start();
    }
}",
            &[2, 4],
        );
        check(
            path,
            "class Device { start() {} }
const d = new Device();
globalThis[k](other).start = fn;
globalThis[k](d).stop = fn;
new Device().§start(); d.§start();",
            &[1, 1],
        );
    }
}

#[test]
fn inline_literal_projections_can_supply_accessors() {
    for path in PATHS {
        for write in [
            "Object.defineProperty(d, 'install', {value: [({})[k]][0]})",
            "Object.defineProperty(d, 'install', {value: [({})[k]].at(0)})",
            "Object.assign(d, {install: [({})[k]].pop()})",
            "Object.assign(d, {install: ({value: ({})[k]}).value})",
            "Reflect.set(d, 'install', [{fn: ({})[k]}][0].fn)",
            "Object.defineProperties(d, {install: [{value: ({})[k]}][0]})",
            "Object.assign(d, [{install: ({})[k]}][0])",
            "Object.assign(d, {install: Object.freeze([({})[k]])[0]})",
            "Object.assign(d, {install: (ok ? [({})[k]] : other)[0]})",
            "Object.defineProperties(d, {install: {value: Array.of(({})[k])[0]}})",
            "Object.assign(d, {install: ({...{fn: ({})[k]}})['fn']})",
            "d.install = [({})[k]][0]",
            "const install = [({})[k]][0]; Object.assign(d, {install})",
        ] {
            possible_installation(path, write);
        }
        check(
            path,
            "class Device { start() {} }
const d = new Device();
Object.assign(d, {install: [helpers.configure][0]});
Object.defineProperty(d, 'other', {value: ({fn: () => table[key]}).fn});
d.§start();",
            &[1],
        );
    }
}

#[test]
fn ordinary_computed_reads_and_constructors_keep_method_cards() {
    for path in PATHS {
        check(
            path,
            "class Device {
    start() {}
}
class Reader {
    read(key) { const n = this[key]; }
}
const d = new Device();
new d[key]('start', getter);
d.§start(); new Device().§start();",
            &[2, 2],
        );
    }
}

#[test]
fn computed_invocation_of_object_forwards_the_write() {
    for path in PATHS {
        for target in [
            "const k = 'call'; Object[k](null, d)",
            "const k = 'bind'; globalThis.Object[k](null, Device.prototype)()",
            r#"Object["ca\x6cl"](null, d)"#,
            "const k = 'apply'; Object[k](null, [d])",
            "Object(Object)[k](null, d)",
            "Object[k](null)(d)",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\n{target}.start = () => 1;\nd.start();"
                ),
                &[1, 3],
            );
        }
    }
}

#[test]
fn computed_calls_on_inline_bound_helpers_keep_replacement_candidates() {
    for path in PATHS {
        for target in [
            "const k = 'call'; Object.bind(null, d)[k]()",
            "const k = 'call', b = 'bind'; Object[b](null, d)[k]()",
            "const k = 'call'; (Object['bind'](null, d))[k]()",
            "const k = 'apply'; Object.bind(null, d)[k]()",
            "const k = 'bind'; Object.bind(null, d)[k]()()",
            r#"Object.bind(null, d)["ca\x6cl"]()"#,
            "const k = 'call'; Object.bind(null)[k](null, Device.prototype)",
            "const k = 'call'; globalThis.Object.bind(null, Device.prototype)[k]()",
            "const k = 'apply'; Object.bind(null)[k](null, [d])",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\n{target}.start = () => 1;\nd.start();"
                ),
                &[1, 3],
            );
        }
        for (call, lines) in [
            (
                "Object.assign.bind(null, d, {start(){return 1}})[k]()",
                &[1, 3][..],
            ),
            (
                "Object.defineProperty.bind(null, d, 'start', {value:()=>1})[k]()",
                &[1],
            ),
            ("Reflect.set.bind(null, d, 'start', ()=>1)[k]()", &[1]),
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\nconst k = 'call'; {call};\nd.start();"
                ),
                lines,
            );
        }
    }
}

#[test]
fn ordinary_computed_call_chains_leave_room_for_unrelated_methods() {
    for path in PATHS {
        check(
            path,
            "class Device { start() {} }
const d = new Device();
factory()[i]()[i]()[i]()[i]()[i]()[i]()[i]()[i]().other = 1;
d.§start();",
            &[1],
        );
    }
}

#[test]
fn constructed_object_can_return_another_constructor() {
    for path in PATHS {
        for target in [
            "new (new Object(Object))(d)",
            "new (new Object(globalThis.Object))(Device.prototype)",
            "new (new (new Object(Object))(Object))(d)",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\n{target}.start = () => 1;\nd.start();"
                ),
                &[1, 3],
            );
        }
    }
}

#[test]
fn patterns_and_iteration_can_install_computed_accessors() {
    for path in PATHS {
        for write in [
            "[d.install] = [({})[k]]",
            "({value:d.install} = {value:({})[k]})",
            "for (d.install of [({})[k]]) {}",
            "[d.install] = [[({})[k]][0]]",
            "for ({value:[d['install']]} of [{value:[({})[k]]}]) {}",
            "[{value:Device.prototype.install}] = [{value:({})[k]}]",
            "[d.install = ({})[k]] = []",
            "[d.install] = Array.of(({})[k])",
        ] {
            possible_installation(path, write);
        }
        check(
            path,
            "class Device { start() {} }
const d = new Device();
Object[k](null, other).start = fn;
new (new Object(Object))(d).stop = fn;
d.§start();",
            &[1],
        );
        check(
            path,
            "class Device { start() {} }
const d = new Device();
[d.install] = [helpers.configure];
for (d.install of [() => table[key]]) {}
const [local] = [table[key]];
for (const item of [table[key]]) {}
d.§start();",
            &[1],
        );
    }
}

#[test]
fn computed_invocations_follow_the_result_of_indirect_bind() {
    for path in PATHS {
        for target in [
            "Object.bind.call(Object, null, d)[k]()",
            "Function.prototype.bind.call(Object, null, d)[k]()",
            "Object.bind.apply(Object, [null, d])[k]()",
            "Object.bind.bind(Object)(null, d)[k]()",
            "Reflect.apply(Object.bind, Object, [null, d])[k]()",
            "Object.bind.call(Object, null)[a](null, [d])",
            "Object.bind.call(Object, null, d)[a]()",
            "Object[b].call(Object, null, d)[k]()",
            "Object.bind[k](Object, null, d)[k]()",
            "Object.bind.call(Object, null, d)['call']()",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\nconst k='call', a='apply', b='bind'; {target}.start = () => 1;\nd.start();"
                ),
                &[1, 3],
            );
        }
        for (call, lines) in [
            (
                "Object.assign.bind.call(Object.assign, null, d, {start(){}})[k]()",
                &[1, 3][..],
            ),
            (
                "Object.assign.bind.apply(Object.assign, [null, d])[a](null, [{start(){}}])",
                &[1, 3],
            ),
            (
                "Reflect.set.bind.call(Reflect.set, null, d, 'start', ()=>1)[k]()",
                &[1],
            ),
            (
                "Object.defineProperty.bind.call(Object.defineProperty, null, d, 'start', {value:()=>1})[k]()",
                &[1],
            ),
            (
                "d.__defineGetter__.bind.call(d.__defineGetter__, d, 'start', ()=>()=>1)[k]()",
                &[1],
            ),
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\nconst k='call', a='apply'; {call};\nd.start();"
                ),
                lines,
            );
        }
    }
}

#[test]
fn computed_invocation_uses_the_explicit_function_receiver() {
    for path in PATHS {
        let source = |call: &str| {
            format!(
                "class Device {{ start() {{}} }}\nconst d = new Device();\nconst k='call', a='apply', b='bind'; {call};\nd.start();"
            )
        };
        for call in [
            "Function.prototype[b].call(Object, null, d)().start = () => 1",
            "const f = Function.prototype[b]; f.call(Object, null, d)().start = () => 1",
            "Function.prototype[b].call(Object, null, d)[k]().start = () => 1",
            "Function.prototype[k].call(Object, null, d).start = () => 1",
            "Function.prototype[a].call(Object, null, [d]).start = () => 1",
            "Function.prototype[k].call(Object.assign, null, d, {start(){}})",
            "Function.prototype[b].apply(Object, [null, d])().start = () => 1",
            "Reflect.apply(Function.prototype[b], Object, [null, d])().start = () => 1",
        ] {
            replacement(path, &source(call), &[1, 3]);
        }
        for call in [
            "Function.prototype[b].call(Object, null, d)().other = 1",
            "Function.prototype[k].call(Object.assign, null, d, {other(){}})",
            "Function.prototype['bind'].call(Object.assign, null, d, {start(){}})",
        ] {
            check(
                path,
                &source(call).replace("d.start();", "d.§start();"),
                &[1],
            );
        }
    }
}

#[test]
fn repeated_computed_bind_keeps_the_visible_target() {
    for path in PATHS {
        for call in [
            "Object.bind(null,d)[b]()[k]().start=()=>1",
            "Object.bind.call(Object,null,d)[b]()[a]().start=()=>1",
            "Object[b](null,d)[b]()[b]()[k]().start=()=>1",
            "Object.assign.bind(null,d)[b](null,{start(){}})[k]()",
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\nconst b='bind', k='call', a='apply'; {call};\nd.start();"
                ),
                &[1, 3],
            );
        }
    }
}

#[test]
fn repeated_computed_calls_preserve_navigation_with_and_without_a_write() {
    for path in PATHS {
        for chain in [
            r#"const i="replace"; "test"[i]("a","b")[i]("b","c")[i]("c","d")[i]("d","e");"#
                .to_string(),
            format!(
                "const i='f'; function factory(){{return {{f(){{return this}}}}}} factory(){};",
                "[i](1,2)".repeat(24)
            ),
            format!("factory(){}.other = 1;", "[i]()".repeat(32)),
        ] {
            let source =
                format!("class Device {{ start() {{}} }}\nconst d = new Device();\n{chain}");
            replacement(
                path,
                &format!("{source} d.start=()=>1;\nd.start();"),
                &[1, 3],
            );
            check(path, &format!("{source}\nd.§start();"), &[1]);
        }
    }
}

#[test]
fn exhausting_computed_choices_keeps_symbols_and_blocks_uncertain_jumps() {
    for path in PATHS {
        let chain = "[b]()".repeat(18);
        for (target, line) in [
            ("d", "d.start();"),
            ("Device.prototype", "new Device().start();"),
        ] {
            replacement(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\nconst b='bind', k='call'; Object.bind(null,{target}){chain}[k]().start=()=>1;\n{line}"
                ),
                &[1, 3],
            );
        }
        replacement(
            path,
            &format!(
                "class Device {{ start() {{}}\nrun() {{ const b='bind', k='call'; Object.bind(null,this){chain}[k]().start=()=>1;\nthis.start(); }} }}"
            ),
            &[1],
        );
    }
}

#[test]
fn indirect_bind_without_a_replacement_keeps_the_method() {
    for path in PATHS {
        for call in [
            "Object.bind.call(Object, null, d)[k]()",
            "Object.assign.bind.call(Object.assign, null, d, {start(){}})",
            "Object.assign.bind.call(Object.assign, null, d, {other(){}})[k]()",
            "Object.assign.bind.call(Object.assign, null, d, {other(){}})[b]()[k]()",
            "Object.assign.bind.call(Object.assign, null, d, {other(){}})[a](null, [])",
            "Object.bind.call(Object, null, d)[k]().other = 1",
        ] {
            check(
                path,
                &format!(
                    "class Device {{ start() {{}} }}\nconst d = new Device();\nconst k='call', a='apply', b='bind'; {call};\nd.§start();"
                ),
                &[1],
            );
        }
    }
}

#[test]
fn object_value_of_returns_the_explicit_receiver() {
    for path in PATHS {
        let source = |write: &str| {
            format!(
                "class Device {{\n  /** Original device. */\n  start() {{}}\n}}\nconst d = new Device();\n{write};\nd.start();"
            )
        };
        // An identifier assignment has no second declaration to add.
        replacement(
            path,
            &source("Object.prototype.valueOf.call(d).start = replacement"),
            &[3],
        );
        for write in [
            "Object.prototype.valueOf.call(d).start = () => 1",
            "Object.prototype.valueOf.call(...[d], other).start = () => 1",
            "Object.prototype.valueOf.apply(d, [other]).start = () => 1",
            "Object.valueOf.call(d).start = () => 1",
            "Reflect.valueOf.call(d).start = () => 1",
            "({}).valueOf.call(d).start = () => 1",
            "Function.prototype.valueOf.call(d).start = () => 1",
            "Array.prototype.valueOf.call(d).start = () => 1",
            "Object.prototype[v][b](d)().start = () => 1",
            "Object[v].call(d, 'unused').start = () => 1",
            "Reflect[v].call(d, 'unused').start = () => 1",
            "const f = Object.prototype.valueOf.bind(d); f().start = () => 1",
            "const f = Object.prototype[ok?'valueOf':'foo']; f.call(d).start = () => 1",
            "const {valueOf:f} = ok ? other : Object.prototype; f.call(d).start = () => 1",
            "Object.prototype.valueOf.call(Device.prototype).start = () => 1",
            "Reflect.apply(Object.prototype.valueOf, d, []).start = () => 1",
            "Object.assign(Object.prototype.valueOf.call(d), {start(){}})",
            "globalThis['Object'][`prototype`]['valueOf'].apply(d, args).start = () => 1",
            "Object.prototype.valueOf.bind(d).call(other).start = () => 1",
            "Function.prototype.call.call(Object.prototype.valueOf, d).start = () => 1",
            "Object.prototype.valueOf[k](d).start = () => 1",
            "Object.prototype[v].call(d).start = () => 1",
            "Object[p][v][k](d).start = () => 1",
            "Object.prototype.valueOf.bind(d)[k]().start = () => 1",
            "Object(Object.prototype).valueOf.call(d).start = () => 1",
            "Object.prototype.valueOf.call(Object.assign)(d, {start(){}})",
            "const identity = Object.prototype.valueOf; identity.call(d).start = () => 1",
            "const {valueOf: identity} = Object.prototype; identity.apply(d, []).start = () => 1",
        ] {
            replacement(path, &source(write), &[3, 6]);
        }
        for write in [
            "Object.prototype.valueOf.call(d).other = () => 1",
            "Object.prototype.valueOf.call(other, d).start = () => 1",
            "Object.prototype.valueOf.bind(other).call(d).start = () => 1",
            "Object.prototype.valueOf.bind(d).start = () => 1",
            "custom.valueOf.call(d).start = () => 1",
            "const alias = Object.prototype[v].call(d)",
            "const alias = Object.prototype[v].call(Device.prototype); alias.other = () => 1",
            "const alias = Object.prototype[v].call(Device); alias.prototype.other = () => 1",
            "const alias = Object.prototype[v].call(d); { const alias = {}; alias.start = () => 1 }",
            "const f = [][v]; const alias = f.call(d); alias.other = () => 1",
            "const alias = Object.prototype[v].call(d); alias.other = () => 1",
            "const f = ({})[v]; f.call(d).other = () => 1",
            "const f = custom[v]; f.call(d).start = () => 1",
            "({/*comment*/ valueOf(){return {}}}).valueOf.call(d).start = () => 1",
            "[].valueOf.call(other, d).start = () => 1",
            "({valueOf(){return {}}}).valueOf.call(d).start = () => 1",
            "Object.prototype[0].call(d).start = () => 1",
            "Object.prototype[v].call(d).other = () => 1",
            "Object.prototype.valueOf[k](d).other = () => 1",
            "Custom.prototype.valueOf.call(d).start = () => 1",
            "Object.prototype.toString.call(d).start = () => 1",
            "const identity = Object.prototype.valueOf; identity.call(d).other = () => 1",
        ] {
            let mut index = Index::default();
            let source = source(write);
            add(&mut index, path, &source);
            for incomplete in [false, true] {
                index.incomplete = incomplete;
                let link = index.links(path).last().unwrap();
                for answer in [link.answer, index.lookup(path, 7, 3)] {
                    assert!(
                        matches!(&answer, Answer::Jump { badge: Badge::Scoped, target }
                            if target.path == path && target.span.line == 3
                                && target.signature == Some("start() {}")
                                && target.documentation == Some("Original device.")),
                        "{path} {source}: {answer:?}"
                    );
                }
            }
        }
    }
}

fn computed_replacement(write: &str) {
    for path in PATHS {
        replacement(
            path,
            &format!(
                "class Device {{\n  /** Original device. */\n  start() {{}}\n}}\nconst d = new Device();\nconst v = 'valueOf'; {write};\nd.start();"
            ),
            &[3, 6],
        );
    }
}

#[test]
fn computed_result_keeps_writes_through_a_saved_receiver() {
    for write in [
        "const alias = Object.prototype[v].call(d); alias.start = () => 1",
        "const alias = Object.prototype[v].call(Device.prototype); alias.start = () => 1",
        "const alias = Object.prototype[v].call(Device); alias.prototype.start = () => 1",
        "const alias = Object.prototype[v].apply(d, []); Object.assign(alias, {start(){}})",
        "const alias = Reflect.apply(Object.prototype[v], d, []); alias.start = () => 1",
        "const alias = Object.prototype[v].bind(d)(); alias.start = () => 1",
        "const a = Object.prototype[v].call(d); const b = [][v].call(a); b.start = () => 1",
        "const a = Object.prototype[v].call(d); const b = a; b.start = () => 1",
        "let alias; alias = Object.prototype[v].call(d); alias.start = () => 1",
        "const alias = Object.prototype[v].call(d, 'other', getter); alias.start = () => 1",
    ] {
        computed_replacement(write);
    }
}

#[test]
fn computed_result_ignores_comments_in_empty_literals() {
    computed_replacement("({/*empty*/}).valueOf.call(d).start = () => 1");
    computed_replacement("({/*a*/ /*b*/})[v].apply(d, []).start = () => 1");
}

#[test]
fn computed_result_of_a_saved_helper_can_be_the_receiver() {
    for write in [
        "const f = ({})[v]; f.call(d).start = () => 1",
        "const f = ({})[v]; Reflect.apply(f, d, []).start = () => 1",
        "const f = ({})[v]; const alias = f.call(d); alias.start = () => 1",
        "const f = [1][v]; f.bind(d)().start = () => 1",
        "const f = ({})[v]; f.call(d, 'other', getter).start = () => 1",
        "const f = ({})[v]; const g = f; g.apply(d, []).start = () => 1",
    ] {
        computed_replacement(write);
    }
}

#[test]
fn computed_result_includes_array_literals() {
    computed_replacement("[].valueOf.call(d).start = () => 1");
    computed_replacement("[1, 2][v].apply(Device.prototype, []).start = () => 1");
    computed_replacement("const {valueOf: f} = []; f.call(d).start = () => 1");
}
