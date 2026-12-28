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
    ['Returns "。" when it is wide.', 'Returns "。" when it is wide.'],
    ["Splits at 。 and at ！ too. More.", "Splits at 。 and at ！ too."],
    ["「はい。」と答える。次の文。", "「はい。」と答える。"],
    ["Required. 名前です。二番目。", "Required. 名前です。"],
  ])
    assert.equal(sentence.exec(text)?.[0], first);
});
