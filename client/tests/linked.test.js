import assert from "node:assert/strict";
import { test } from "node:test";
import { load } from "./load.js";

test("a link in a document leads to a file of the repository or nowhere", async () => {
  const { linked } = await load("linked.ts");
  const from = "docs/guide/one.md";
  for (const [destination, path, place] of [
    ["two.md", "docs/guide/two.md"],
    ["./two.md#The%20end", "docs/guide/two.md", { heading: "The end" }],
    ["../a%20b.md?plain=1#x", "docs/a b.md", { heading: "x" }],
    ["../../src/main.rs#L12-L14", "src/main.rs", { line: 12 }],
    ["/README.md", "README.md"],
    ["#here", from, { heading: "here" }],
    ["../", "docs"],
    ["..", "docs"],
    ["../../", ""],
    ["100%.md", "docs/guide/100%.md"],
  ])
    assert.deepEqual(
      linked(from, destination),
      { path, ...place },
      destination,
    );
  for (const outside of [
    "../../../etc/passwd",
    "/../x.md",
    "%2e%2e/../../../x.md",
  ])
    assert.equal(linked(from, outside), undefined, outside);
});

test("headings have the names that links use for them", async () => {
  const { headingName } = await load("linked.ts");
  const taken = new Map();
  const names = [
    "What's new?",
    "What\u2019s new",
    "C++ & Rust_2",
    "\u00c9tat 1.2",
  ].map((text) => headingName(text, taken));
  assert.deepEqual(names, [
    "whats-new",
    "whats-new-1",
    "c--rust_2",
    "\u00e9tat-12",
  ]);
});
