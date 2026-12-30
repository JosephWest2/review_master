import assert from "node:assert/strict";
import { test } from "node:test";
import { load } from "./load.js";

// The browser takes 64 KiB of requests that outlive a page, those under way included.
test("a page that goes away sends the choice under way and the newest that fit", async (t) => {
  let leave;
  globalThis.window = { addEventListener: (_name, then) => (leave = then) };
  globalThis.localStorage = { getItem: () => "session" };
  const sent = [];
  t.mock.method(globalThis, "fetch", (_url, init) => {
    return new Promise((answer) => sent.push({ ...init, answer }));
  });
  const { inTurn } = await load("api.ts");
  const list = inTurn();
  const choose = (item, ranges = 1) => {
    const lines = Array.from({ length: ranges }, (_, i) => [i, i]);
    const target = { path: "é".repeat(60), lines };
    const saved = list.send("check_item", { repo: "/r", item, target });
    return saved.catch((error) => error);
  };
  const many = (name, n) =>
    Array.from({ length: n }, (_, i) => choose(`${name}${i}`));
  // What goes out at the end, and an answer to all that is under way.
  async function leaves() {
    await new Promise(setImmediate);
    leave();
    const [first, last] = sent.splice(0);
    assert.ok(first.keepalive && last.keepalive);
    const bytes = Buffer.byteLength(first.body) + Buffer.byteLength(last.body);
    assert.ok(bytes <= 65_536);
    const { shared, choices } = JSON.parse(last.body);
    assert.equal(shared.repo, "/r");
    assert.ok(!choices[0].input.repo);
    const items = choices.map(({ input }) => input.item);
    first.answer(Response.json("first"));
    last.answer(Response.json(items.map((answer) => ({ answer }))));
    return { bytes, items };
  }
  const names = (name, from, to) =>
    Array.from({ length: to - from }, (_, i) => `${name}${from + i}`);

  // Nothing older than one that does not fit, so that it does not win.
  const first = choose("under way", 1500);
  const older = [...many("old", 3), choose("large", 6000)];
  const newer = many("new", 20);
  const { items } = await leaves();
  assert.deepEqual(items, ["under way", ...names("new", 0, 20)]);
  assert.equal(await first, "first");
  assert.deepEqual(await Promise.all(newer), names("new", 0, 20));
  // They share one error, for one message.
  const errors = new Set(await Promise.all(older));
  assert.equal(errors.size, 1);
  assert.match([...errors][0].message, /not saved.*: 4$/);

  // All of the room is there again, and is used.
  choose("under way", 1500);
  many("n", 400);
  const full = await leaves();
  const [, ...rest] = full.items;
  assert.ok(full.bytes > 64_500);
  assert.deepEqual(rest, names("n", 400 - rest.length, 400));

  // An answer that has only begun still takes its room.
  choose("under way", 1500);
  many("m", 400);
  await new Promise(setImmediate);
  sent[0].answer(new Response(new ReadableStream()));
  await leaves();
});
