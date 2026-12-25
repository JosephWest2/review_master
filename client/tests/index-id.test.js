import assert from "node:assert/strict";
import { test } from "node:test";
import { sameAttached, sameIndex, settled } from "../src/viewer/index-id.ts";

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

test("files that the parser left out do not count as a change of what is attached", () => {
  for (const [a, b, same] of [
    [null, "without-0a", true],
    ["without-0a", "", true],
    ["x:without-0a", "x", true],
    ["x:y:without-0a", "x", false],
    ["without-0a", "x", false],
    ["x", "", false],
  ]) {
    assert.equal(sameAttached(a, b), same, `${a} and ${b}`);
    assert.equal(sameAttached(b, a), same, `${b} and ${a}`);
  }
});

test("whoever keeps the id of an index being built takes over the next one", () => {
  for (const [kept, id, next] of [
    ["x:pending", "x:without-0a", "x:without-0a"],
    ["x:pending", "x", "x"],
    ["pending", null, null],
    ["x:pending", "x:pending", "x:pending"],
    ["x:without-0a", "x:pending", "x:without-0a"],
    [null, "pending", null],
  ])
    assert.equal(settled(kept, id), next, `${kept} and ${id}`);
});
