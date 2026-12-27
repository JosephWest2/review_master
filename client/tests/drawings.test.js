import assert from "node:assert/strict";
import { test } from "node:test";
import { load } from "./load.js";

test("a diagram keeps its state where it moves, and an edited one at its line", async () => {
  const { match } = await load("drawings.ts");
  const old = { line: 3, height: 90, open: true, source: 1 };
  const takes = (...now) =>
    match(
      [old],
      now.map(([line, source]) => ({ line, source })),
    );
  assert.deepEqual(takes([3, 1]), [old]);
  assert.deepEqual(takes([3, 2]), [old]);
  assert.deepEqual(takes([3, 2], [9, 1]), [undefined, old]);
  // Of two that are equal only one takes it.
  assert.deepEqual(takes([3, 1], [9, 1]), [old, undefined]);
  assert.deepEqual(takes([5, 1], [9, 1]), [old, undefined]);
  assert.deepEqual(takes([1, 1], [3, 1]), [undefined, old]);
});
