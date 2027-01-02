import assert from "node:assert/strict";
import { test } from "node:test";
import { load } from "./load.js";

// Rows of a file with only added lines, which has no other line to go by.
function added(lines) {
  const row = (i) => lines[i] && { head: { line: i + 1, text: lines[i][1] } };
  return {
    at: (_, line) => row(line - 1),
    locate: async (_, line) => (lines[line - 1] ? line - 1 : undefined),
    ensure: async () => {},
    find: async (wanted) => wanted.map(() => undefined),
  };
}

test("the cursor finds its line again after edits on any side of it", async () => {
  const { followed, textAround } = await load("viewer/place.ts");
  const shape = (n) => [
    `function f${n}() {`,
    "  if (x) {",
    "    go();",
    "  }",
    "}",
    "",
  ];
  // Each line has an identity beside its text, to see where it went.
  const mark = (lines, from = 0) => lines.map((text, i) => [from + i, text]);
  const before = mark(Array.from({ length: 100 }, (_, n) => shape(n)).flat());
  const more = (n) =>
    mark(
      Array.from({ length: n }, (_, i) => `new${i}();`),
      -n,
    );
  // Another function of the same shape, which can be taken for the right one.
  const alike = mark(shape("New"), -6);
  const insert = (list, i, lines) => [
    ...list.slice(0, i),
    ...lines,
    ...list.slice(i),
  ];
  const go = async (cursor, after, from = before) => {
    const place = {
      side: "head",
      line: 280,
      headId: "old",
      active: {
        side: "head",
        line: cursor + 1,
        around: textAround(added(from), cursor + 1),
      },
    };
    const page = { after: { id: "new" }, head: { lines: after.length } };
    const { active } = await followed(added(after), page, place);
    return after[active.line - 1][0];
  };
  // A name, a brace, a blank line and a line that is in every function.
  for (const cursor of [300, 304, 305, 302])
    for (const [what, after] of [
      ["lines above", insert(before, 0, more(5))],
      ["many lines above", insert(before, 0, more(300))],
      ["a function above", insert(before, 60, alike)],
      ["a function right above", insert(before, 300, alike)],
      ["less above", before.slice(12)],
      ["lines below", insert(before, 320, more(5))],
      ["both", insert(insert(before, 330, more(3)), 6, alike)],
      ["lines right above it", insert(before, cursor, more(3))],
      ["lines right below it", insert(before, cursor + 1, more(3))],
      ["a long block right above it", insert(before, cursor, more(150))],
      ["a long block right below it", insert(before, cursor + 1, more(150))],
    ])
      assert.equal(
        await go(cursor, after),
        cursor,
        `${before[cursor][1]}, ${what}`,
      );

  // The line itself changed, and its old text is there once more. Then the block
  // around it is indented, and the same between equal tests.
  const test = (n, total) => [
    `test("case ${n}", () => {`,
    `  const r = run(${n});`,
    `  expect(r.total).toBe(${total});`,
    "});",
  ];
  const cases = (total) =>
    mark(Array.from({ length: 60 }, (_, n) => test(n, total(n))).flat());
  const tests = cases((n) => (n === 20 || n === 50 ? 3 : 100 + n));
  const edited = tests.map(([i, text]) => [
    i,
    i === 202 ? "  edited();" : text,
  ]);
  assert.equal(await go(202, edited, tests), 202, "edited");
  const pushed = insert(edited, 150, more(5));
  assert.equal(await go(202, pushed, tests), 202, "edited and pushed along");
  // The edited line is between what is left of the lines around it.
  const less = (from, to) => edited.filter(([i]) => i < from || i > to);
  assert.equal(await go(202, less(199, 201), tests), 202, "none above");
  const alone = less(199, 205);
  alone.splice(199, 0, edited[202]);
  assert.equal(await go(202, alone, tests), 202, "none on either side");
  const indented = tests.map(([i, text]) => [
    i,
    Math.abs(i - 202) < 16 ? `  ${text}` : text,
  ]);
  assert.equal(await go(202, indented, tests), 202, "indented");
  const equal = mark(Array.from({ length: 5 }, () => test(1, 3)).flat());
  for (const cursor of [2, 10, 18]) {
    const one = equal.map(([i, text]) => [
      i,
      i === cursor ? "  edited();" : text,
    ]);
    assert.equal(
      await go(cursor, one, equal),
      cursor,
      `equal tests, ${cursor}`,
    );
  }
  // The first and the last line of the file are gone.
  assert.equal(await go(0, tests.slice(1), tests), 1);
  assert.equal(await go(239, tests.slice(0, -1), tests), 238);

  // The whole block is another one, and has only braces in common with the rest.
  const plain = mark(
    Array.from(
      { length: 300 },
      (_, i) => ["}", ""][(i % 6) - 4] ?? `line${i}();`,
    ),
  );
  const rewritten = plain.map(([i, text]) => [
    i,
    Math.abs(i - 150) < 20 ? `new${i}();` : text,
  ]);
  assert.equal(await go(150, rewritten, plain), 150, "another block");

  // Nothing says where it is, so the cursor stays at its height on the screen.
  const gone = before.map(([i]) => [i, `other${i}();`]);
  assert.equal(await go(304, gone), 304);
  const braces = gone.map(([i, text]) => [i, i % 3 ? text : "}"]);
  assert.equal(await go(304, braces), 304);
  const few = gone.map(([i, t]) => [
    i,
    i > 320 && i < 324 ? shape(0)[i - 318] : t,
  ]);
  assert.equal(await go(304, few), 304);
});

test("the rows on screen are the same only as they were", async () => {
  const { sameRows } = await load("viewer/place.ts");
  const file = (lines) => ({
    data: new Map(
      lines.map((text, i) => [
        i,
        { head: { line: i + 1, text }, base: null, changed: false },
      ]),
    ),
  });
  const lines = Array.from({ length: 60 }, (_, i) => `line ${i}`);
  const same = (after, by) => sameRows(file(lines), file(after), 20, 39, by);
  assert.equal(same(["new", ...lines, "more"], 1), true);
  assert.equal(same(["new", ...lines], 0), false);
  assert.equal(same(lines.with(30, "changed"), 0), false);
  assert.equal(same(lines.slice(0, 39), 0), false);
});

test("a place of another shape opens its file without its lines", async () => {
  const { sound } = await load("navigation.ts");
  const position = {
    side: "head",
    line: 20,
    offset: 0.5,
    baseId: "",
    went: { path: "a.ts", side: "head", line: 1, columns: [1, 0] },
    active: { side: "head", line: 21, column: 1, around: [null, "a"] },
  };
  const place = { exploration_id: "a", target: { path: "a.ts" }, position };
  const bare = { exploration_id: "a", target: { path: "a.ts" } };
  assert.deepEqual(sound(place), place);
  assert.deepEqual(sound({ review_id: "rv_1" }), { review_id: "rv_1" });
  for (const other of [
    { row: 20 },
    { ...position, side: "new" },
    { ...position, line: null },
    { ...position, active: { side: "head" } },
    [],
    null,
  ])
    assert.deepEqual(sound({ ...place, position: other }), bare);
  assert.deepEqual(sound({ ...place, opened: { runs: 1 } }), bare);
  const target = { path: "a.ts", lines: ["1-2"] };
  assert.deepEqual(sound({ ...bare, target }), bare);
});

test("without a cursor in view the line at the top holds the place", async () => {
  const { followed, textAround } = await load("viewer/place.ts");
  const lines = Array.from({ length: 300 }, (_, i) => ["", `line ${i}`]);
  const more = Array.from({ length: 31 }, (_, i) => ["", `new ${i}`]);
  const place = {
    side: "head",
    line: 200,
    offset: 5,
    headId: "old",
    around: textAround(added(lines), 200),
  };
  const after = [...more, ...lines];
  const page = { after: { id: "new" }, head: { lines: after.length } };
  const { line, offset } = await followed(added(after), page, place);
  assert.deepEqual([line, offset], [231, 5]);
});
