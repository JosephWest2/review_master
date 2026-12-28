import assert from "node:assert/strict";
import { test } from "node:test";
import { load } from "./load.js";

test("the first sentence of a comment", async () => {
  const { sentence } = await load("viewer/documentation.ts");
  for (const [text, first] of [
    ["Adds two, e.g. 1 and 2. Then more.", "Adds two, e.g. 1 and 2."],
    ["最初の文です。二番目の文。", "最初の文です。"],
    ["Required. The name of it. More.", "Required. The name of it."],
    ["Output only. Its size.", "Output only. Its size."],
    ["Required.", "Required."],
  ])
    assert.equal(sentence.exec(text)?.[0], first);
});
