import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (file) =>
  readFileSync(
    new URL(`../src/reference/${file}.txt`, import.meta.url),
    "utf8",
  );

test("every reference has a distinct key, declaration and explanation", () => {
  const keys = new Set();
  for (const line of read("catalog").trim().split("\n")) {
    const [key, form, help, ...extra] = line.split("|");
    assert.deepEqual(extra, []);
    assert.ok(!keys.has(key), key);
    keys.add(key);
    const [family, name] = key.split(".");
    assert.match(family, /^(python|statistics|go|rust|js)$/);
    assert.ok(form.includes(name), key);
    if (family === "python" || family === "statistics")
      assert.ok(form.includes(`${name}(`), key);
    assert.ok(help.length >= 18, key);
  }
  assert.equal(keys.size, 164);
});

test("the syntax runs reconstruct both complete CPython 3.14.10 files", () => {
  for (const [file, expected] of [
    [
      "bltinmodule.c",
      "25234c39aafcd1da77b9cf94938d9e72ffcbee9e76aed34fa6b235cc8ffe970a",
    ],
    [
      "statistics.py",
      "b7558385a2005432c0ae74a222866316bf4f9c3ed448555659e7014b1077173a",
    ],
  ]) {
    const text = JSON.parse(read(file))
      .map((row) => row.map(([token]) => token).join(""))
      .join("\n");
    assert.equal(createHash("sha256").update(text).digest("hex"), expected);
  }
});
