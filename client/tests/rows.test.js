import assert from "node:assert/strict";
import { test } from "node:test";
import { load } from "./load.js";

test("a failed request is made again, unless the daemon refuses it", async (t) => {
  const { answered } = await load("viewer/rows.ts");
  t.mock.method(globalThis, "setTimeout", (run) => setImmediate(run));
  const run = async (...answers) => {
    const told = new Set();
    const ask = async () => {
      const error = answers.shift();
      if (error) throw error;
    };
    const fail = (error) => {
      const message = [error.message];
      told.add(message);
      return () => told.delete(message);
    };
    const there = await answered(ask, new AbortController().signal, fail);
    return { there, told: [...told].flat(), left: answers.length };
  };
  const lost = new TypeError("lost");
  const refused = new Error("refused");
  // The message goes once the rows are there.
  assert.deepEqual(await run(lost, lost, undefined), {
    there: true,
    told: [],
    left: 0,
  });
  assert.deepEqual(await run(lost, lost, refused, undefined), {
    there: false,
    told: ["lost", "refused"],
    left: 1,
  });
});
