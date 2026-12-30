import assert from "node:assert/strict";
import { test } from "node:test";
import { load } from "./load.js";

// The browser takes 64 KiB of requests that outlive a page, those under way included.
test("a page that goes away sends what fits, and never an older choice for a newer one", async (t) => {
  let leave;
  globalThis.window = { addEventListener: (_name, then) => (leave = then) };
  globalThis.localStorage = { getItem: () => "session" };
  const sent = [];
  t.mock.method(globalThis, "fetch", (_url, init) => {
    sent.push(init);
    return new Promise((resolve) => (init.answer = resolve));
  });
  const { inTurn } = await load("api.ts");
  const list = inTurn();
  const lines = (n) => Array.from({ length: n }, (_, i) => [i, i]);
  const choose = (item, read, ranges, index) => {
    const target = { path: "é".repeat(60), lines: lines(ranges) };
    const range = index === undefined ? undefined : { side: "head", index };
    const saved = list.send("check_item", {
      repo: "/r",
      item,
      target,
      read,
      range,
    });
    return saved.catch((error) => error.message);
  };
  choose("under way", true, 2000);
  const large = [choose("large", true, 1), choose("large", false, 6000)];
  const small = [];
  for (let i = 0; i < 100; i++) small.push(choose(`s${i}`, true, 1));
  const parts = [0, 1, 2].map((i) => choose("parts", true, 700, i));
  // The later one speaks for this one too.
  const last = choose("s0", false, 1);
  await new Promise(setImmediate);
  leave();
  const bytes = sent
    .filter((s) => s.keepalive)
    .map((s) => Buffer.byteLength(s.body));
  assert.equal(sent.length, 2);
  assert.ok(sent[1].keepalive);
  assert.ok(bytes.reduce((a, b) => a + b) <= 65_536);
  const { shared, choices } = JSON.parse(sent[1].body);
  assert.equal(shared.repo, "/r");
  assert.ok(!choices[0].input.repo);
  const what = choices.map(
    ({ input }) => `${input.item} ${input.range?.index ?? input.read}`,
  );
  // Not the older choice of the large entry, as the newer one does not fit.
  assert.ok(!what.some((w) => w.startsWith("large")));
  assert.equal(what.length, 102);
  assert.deepEqual(what.slice(-3), ["parts 1", "parts 2", "s0 false"]);
  const answers = choices.map(({ input }) => ({ answer: input.item }));
  sent[1].answer(Response.json(answers));
  sent[0].answer(Response.json({}));
  assert.equal(await small[0], "s0");
  assert.equal(await last, "s0");
  assert.equal(await small[99], "s99");
  assert.equal(await parts[2], "parts");
  for (const lost of [...large, parts[0]])
    assert.match(await lost, /closed before/);
});
