import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (name) =>
  readFileSync(new URL(`../src/icons/${name}`, import.meta.url), "utf8");
const [head, ...rows] = read("kinds.tsv")
  .trim()
  .split("\n")
  .map((line) => line.split("\t"));

test("each kind of file has names of its own", () => {
  const names = rows.flatMap(([files]) => files.split(" "));
  assert.deepEqual(
    names.filter(
      (name, i) => names.indexOf(name) !== i || name !== name.toLowerCase(),
    ),
    [],
  );
  // What is left takes these.
  assert.ok(names.includes("*") && names.includes("*/"));
});

for (const set of head.slice(1))
  test(`${set} draws every kind, and nothing that no kind uses`, () => {
    const drawn = [
      ...read(`${set}.svg`).matchAll(/<symbol id="file-icon-([^"]+)"/g),
    ];
    const wanted = rows.map((row) =>
      row[head.indexOf(set)].replace(/[#:]+/g, "-"),
    );
    assert.deepEqual(
      drawn.map(([, id]) => id).sort(),
      [...new Set(wanted)].sort(),
    );
  });
