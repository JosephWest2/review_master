import assert from "node:assert/strict";
import { beforeEach, mock, test } from "node:test";
import { load } from "./load.js";

// As much of a page as the module looks at.
class Element extends EventTarget {
  dataset = {};
  constructor(name, parent, { code = false, field = false } = {}) {
    super();
    Object.assign(this, { name, parent, code, field });
  }
  contains(other) {
    for (let el = other; el; el = el.parent) if (el === this) return true;
    return false;
  }
  closest() {
    for (let el = this; el; el = el.parent) if (el.code) return el;
    return null;
  }
  checkVisibility() {
    return !this.hidden;
  }
  matches() {
    return this.field;
  }
}
const page = new Element("page");
const code = new Element("code", page, { code: true });
const header = new Element("header", page);
globalThis.Element = Element;

let active;
let listen;
const send = (type, target, more = {}) =>
  document.dispatchEvent(
    Object.defineProperties(
      new Event(type),
      Object.fromEntries(
        Object.entries({ target, ...more }).map(([key, value]) => [
          key,
          { value },
        ]),
      ),
    ),
  );
let x = 0;
// Moves the pointer onto an element, and waits there.
function move(target, ms = 200, by = 10) {
  x += by;
  send("pointermove", target, { clientX: x, clientY: 0, buttons: 0 });
  mock.timers.tick(ms);
}
const arrow = (target) =>
  Object.defineProperty(
    Object.assign(new Event("keydown"), {
      key: "ArrowDown",
      altKey: false,
      ctrlKey: false,
      shiftKey: false,
    }),
    "target",
    { value: target },
  );
const closed = [];
// Opens something. The page closes it by ending its owner.
function open(name, { parent = page, ...keys } = {}) {
  const el = new Element(name, parent, { code: keys.code });
  listen.createRoot((dispose) => {
    const close = () => {
      closed.push(name);
      dispose();
    };
    active.opens(el, close, keys);
    el.close = close;
  });
  return el;
}
const name = () => active.activeThing()?.el.name;
const close = () => active.activeThing()?.close();

beforeEach(async () => {
  mock.timers.reset();
  mock.timers.enable({ apis: ["setTimeout"] });
  closed.length = 0;
  x = 0;
  globalThis.document = Object.assign(new EventTarget(), {
    documentElement: new EventTarget(),
    activeElement: null,
  });
  active = await load("active.ts");
  listen = await import("solid-js");
});

test("the pointer chooses by resting, in both directions", () => {
  const list = open("list");
  const summary = open("summary");
  assert.equal(name(), "summary");
  move(list);
  assert.equal(name(), "list");
  move(summary);
  assert.equal(name(), "summary");
  move(list, 60);
  assert.equal(name(), "summary");
  // Over the code or nothing at all the last one stays.
  move(code);
  move(header);
  assert.equal(name(), "summary");
  close();
  close();
  close();
  assert.deepEqual(closed, ["summary", "list"]);
});

test("crossing something does not count, however wide it is", () => {
  const list = open("list");
  open("summary");
  for (let i = 0; i < 20; i++) move(list, 16, 40);
  move(header);
  assert.equal(name(), "summary");
  // Moving about on it does.
  for (let i = 0; i < 20; i++) move(list, 16, i % 2 ? 6 : -6);
  assert.equal(name(), "list");
  // Out of the window from there is not a rest.
  open("message");
  move(list, 20);
  document.documentElement.dispatchEvent(new Event("pointerleave"));
  mock.timers.tick(500);
  assert.equal(name(), "message");
});

test("only a pointer that moves counts", () => {
  const list = open("list");
  move(list);
  open("summary");
  // The browser repeats the last move when the page changes under the pointer.
  move(list, 200, 0);
  move(list, 200, 1);
  assert.equal(name(), "summary");
  move(list, 200, 5);
  assert.equal(name(), "list");
});

test("what is pressed, scrolled or reached with Tab is active at once", () => {
  const list = open("list");
  const summary = open("summary");
  send("pointerdown", list);
  assert.equal(name(), "list");
  send("wheel", summary, { timeStamp: 1000 });
  assert.equal(name(), "summary");
  document.activeElement = list;
  send("keyup", list, { key: "Tab" });
  assert.equal(name(), "list");
  // The rest of the same turn of the wheel takes nothing back.
  send("wheel", summary, { timeStamp: 1100 });
  assert.equal(name(), "list");
  // Neither does a pointer that was on its way.
  move(summary, 50);
  send("pointerdown", list);
  mock.timers.tick(500);
  assert.equal(name(), "list");
  active.reopens(summary);
  assert.equal(name(), "summary");
});

test("the keys that move go to the active one until the code is used", () => {
  const steps = [];
  const list = open("list", { step: (delta) => steps.push(delta) });
  const press = () => active.moves(arrow(page));
  assert.ok(press());
  // A step in a list leads to the code too, and the next key can be another one.
  active.steps();
  active.reads();
  assert.ok(press());
  send("keydown", page);
  active.reads();
  assert.ok(!press());
  assert.equal(name(), "list");
  move(list);
  assert.ok(press());
  move(code);
  assert.ok(!press());
  // Closing something leads back to the code, if that was before it.
  open("bar").close();
  assert.ok(!press());
  // What opens without being asked for leaves them there.
  open("shown", { step: (delta) => steps.push(delta), unasked: true });
  assert.ok(!press());
  assert.deepEqual(steps, [1, 1, 1]);
});

test("what opens by itself as the reader goes on comes behind the rest", () => {
  const card = () => open("card", { behind: true, step: () => {} });
  const summary = open("summary", { step: () => {} });
  move(summary);
  card();
  // The browser repeats the last move over what opened there.
  move(summary, 200, 0);
  assert.equal(name(), "summary");
  assert.ok(active.moves(arrow(page)));
  close();
  assert.equal(name(), "card");
  assert.ok(!active.moves(arrow(page)));
  close();
  // Under a pointer that is still, it stays there.
  const pane = open("pane");
  const second = card();
  move(second, 200, 1);
  assert.equal(name(), "pane");
  move(second);
  assert.equal(name(), "card");
  assert.ok(active.moves(arrow(page)));
  move(pane);
  assert.equal(name(), "pane");
  // A list that an agent opens goes first.
  open("list", { unasked: true });
  assert.equal(name(), "list");
});

test("a key that moves stays with a text field", () => {
  open("list", { step: () => assert.fail("the list took it") });
  const field = new Element("field", page, { field: true });
  assert.ok(!active.moves(arrow(field)));
});

test("a list inside the second pane goes before it", () => {
  const pane = open("pane");
  const inner = new Element("inner", pane, { code: true });
  const list = open("list", { parent: inner });
  // Its code is part of the pane.
  move(inner);
  assert.equal(name(), "list");
  const summary = open("summary", { step: () => assert.fail("not the code") });
  move(inner);
  assert.equal(name(), "list");
  // The keys that move are for the code there.
  assert.ok(!active.moves(arrow(inner)));
  list.close();
  assert.equal(name(), "pane");
  move(code);
  assert.equal(name(), "pane");
  move(summary);
  assert.equal(name(), "summary");
});

test("what is out of sight closes last", () => {
  const pane = open("pane");
  const list = open("list", { parent: pane });
  assert.equal(active.lastOf([pane, undefined]), pane);
  list.hidden = true;
  assert.equal(name(), "pane");
  pane.close();
  assert.equal(name(), "list");
});

test("the bar of a search goes before its results", () => {
  const bar = open("bar");
  const results = open("results", { unasked: true, first: () => bar });
  send("pointerdown", results);
  assert.equal(name(), "bar");
  close();
  assert.equal(name(), "results");
});

test("a drag belongs to where it began", () => {
  const list = open("list");
  open("summary");
  x += 10;
  send("pointermove", list, { clientX: x, clientY: 0, buttons: 1 });
  mock.timers.tick(500);
  assert.equal(name(), "summary");
});

test("a text field keeps the keys of what it belongs to", () => {
  const box = open("box");
  const list = open("list");
  document.activeElement = new Element("field", box, { field: true });
  move(list);
  assert.equal(name(), "box");
  document.activeElement = null;
  assert.equal(name(), "list");
});

test("the active one is marked while there is a choice", async () => {
  const marked = async (...els) => {
    await Promise.resolve();
    return els.map((el) => "foremost" in el.dataset);
  };
  const list = open("list");
  assert.deepEqual(await marked(list), [false]);
  const summary = open("summary");
  assert.deepEqual(await marked(list, summary), [false, true]);
  move(list);
  assert.deepEqual(await marked(list, summary), [true, false]);
  summary.close();
  assert.deepEqual(await marked(list, summary), [false, false]);
});
