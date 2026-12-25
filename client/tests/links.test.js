import assert from "node:assert/strict";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

// The page holds the links of one index. Then the server drops that index and
// builds it again. `ids` are what it says about it, one request after another.
async function check(t, ids, { held = "x:without-0a", focus = true } = {}) {
  const vite = await createServer({
    root: fileURLToPath(new URL("..", import.meta.url)),
    logLevel: "error",
    server: { middlewareMode: true, ws: false },
    optimizeDeps: { noDiscovery: true },
  });
  t.after(() => vite.close());
  const { FileLinks } = await vite.ssrLoadModule("/src/viewer/links.ts");
  t.mock.method(globalThis, "fetch", async (_, { body }) => {
    const { action } = JSON.parse(body);
    requests.push(action);
    const id = action === "links" ? "x:without-0b" : ids.shift();
    const links = { links: [], next: null, pending: false, attachment: id };
    return Response.json(action === "links" ? links : { head: id, base: null });
  });
  const requests = [];
  globalThis.document = { hasFocus: () => focus };
  globalThis.localStorage = { getItem: () => "credential" };
  t.after(() => {
    delete globalThis.document;
    delete globalThis.localStorage;
  });
  const links = new FileLinks();
  links.answers = {
    head: { links: [], next: null, pending: false, attachment: held },
    base: null,
  };
  const told = [];
  links.attachmentChanged = (side, id) => told.push([side, id]);
  const closed = new AbortController();
  t.after(() => closed.abort());
  const page = { path: "a.ts", head: { lines: 1 }, base: { lines: 0 } };
  links.watch({ path: "a.ts" }, page, () => {}, closed.signal, assert.fail);
  await links.check();
  for (let i = 0; i < 100; i++)
    await new Promise((resolve) => setImmediate(resolve));
  return { requests, told, id: () => links.attachment("head") };
}

test("a page asks again until the index it held is built again", async (t) => {
  // The server says nothing by itself when it no longer knows the old id.
  const { requests, told, id } = await check(t, [
    "x:pending",
    "x:pending",
    "x:without-0b",
  ]);
  assert.deepEqual(requests, [...Array(3).fill("attachments"), "links"]);
  assert.deepEqual(told, [["head", "x:without-0b"]]);
  assert.equal(id(), "x:without-0b");
});

test("an index built again with the same result changes nothing", async (t) => {
  const { requests, told } = await check(t, ["x:pending", "x:without-0a"]);
  assert.deepEqual(requests, Array(2).fill("attachments"));
  assert.deepEqual(told, []);
});

test("links read while an index was being built are read again", async (t) => {
  const { requests, told } = await check(t, ["x:without-0b"], {
    held: "x:pending",
  });
  assert.deepEqual(requests, ["attachments", "links"]);
  assert.deepEqual(told, [["head", "x:without-0b"]]);
});

// Three pages that ask at a time push each other's index out of the server.
test("a page without the focus asks once", async (t) => {
  const ids = ["x:pending", "x:pending", "x:without-0b"];
  const { requests, told } = await check(t, ids, { focus: false });
  assert.deepEqual(requests, ["attachments"]);
  assert.deepEqual(told, []);
});
