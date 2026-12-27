import assert from "node:assert/strict";
import { test } from "node:test";
import { load } from "./load.js";

test("a failed request is made again, unless the daemon refuses it", async (t) => {
  const { answered } = await load("viewer/rows.ts");
  t.mock.method(globalThis, "setTimeout", (run) => setImmediate(run));
  const run = async (...answers) => {
    const told = new Set();
    const stop = new AbortController();
    const ask = async () => {
      const error = answers.shift();
      if (error === left) stop.abort();
      if (error) throw error;
    };
    const fail = (error) => {
      const message = [error.message];
      told.add(message);
      return () => told.delete(message);
    };
    const there = await answered(ask, stop.signal, fail);
    return { there, told: [...told].flat(), left: answers.length };
  };
  const lost = new TypeError("lost");
  const refused = new Error("refused");
  const left = new TypeError("left");
  // The message goes once the rows are there.
  assert.deepEqual(await run(lost, lost, undefined), {
    there: true,
    told: [],
    left: 0,
  });
  // Or once nobody waits for them.
  assert.deepEqual(await run(lost, left, undefined), {
    there: false,
    told: [],
    left: 1,
  });
  assert.deepEqual(await run(lost, lost, refused, undefined), {
    there: false,
    told: ["lost", "refused"],
    left: 1,
  });
});
