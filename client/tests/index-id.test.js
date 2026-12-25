import assert from "node:assert/strict";
import { test } from "node:test";
import { sameIndex } from "../src/viewer/index-id.ts";

test("an index that is still being built counts as a change only for its attached part", () => {
  for (const [a, b, same] of [
    [null, null, true],
    [null, "without-0a", false],
    ["without-0a", "without-0b", false],
    ["without-0a", "failed", false],
    // Dropped or restarted, and being built again.
    [null, "pending", true],
    ["without-0a", "pending", true],
    ["x:y:without-0a", "x:y:pending", true],
    ["x:y", "x:y:pending", true],
    ["x:y:without-0a", "x:pending", false],
    ["x", "pending", false],
    // No answer has arrived yet.
    [undefined, "pending", false],
  ]) {
    assert.equal(sameIndex(a, b), same, `${a} and ${b}`);
    assert.equal(sameIndex(b, a), same, `${b} and ${a}`);
  }
});
