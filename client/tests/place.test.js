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
  const go = async (cursor, after) => {
    const place = {
      side: "head",
      line: 280,
      headId: "old",
      active: {
        side: "head",
        line: cursor + 1,
        around: textAround(added(before), cursor + 1),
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
    ])
      assert.equal(
        await go(cursor, after),
        cursor,
        `${before[cursor][1]}, ${what}`,
      );

  // Nothing says where it is, so the cursor stays at its height on the screen.
  const gone = before.map(([i]) => [i, `other${i}();`]);
  assert.equal(await go(304, gone), 304);
  const braces = gone.map(([i, text]) => [i, i % 3 ? text : "}"]);
  assert.equal(await go(304, braces), 304);
});
