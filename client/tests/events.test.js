import assert from "node:assert/strict";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

// What the page asks for news, and what ends its wait.
async function asks(t, { userAgent = "Chrome", hidden }) {
  const vite = await createServer({
    root: fileURLToPath(new URL("..", import.meta.url)),
    logLevel: "error",
    server: { middlewareMode: true, ws: false },
    optimizeDeps: { noDiscovery: true },
  });
  t.after(() => vite.close());
  const storage = { getItem: () => "credential", setItem() {} };
  const globals = {
    document: Object.assign(new EventTarget(), { hidden }),
    localStorage: storage,
    sessionStorage: { ...storage, getItem: () => "0" },
    navigator: { userAgent, platform: "Linux" },
  };
  for (const [name, value] of Object.entries(globals))
    Object.defineProperty(globalThis, name, { value, configurable: true });
  const { stream } = await vite.ssrLoadModule("/src/events.ts");
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const asked = [];
  const closed = new AbortController();
  t.mock.method(globalThis, "fetch", async (_, { body }) => {
    asked.push(JSON.parse(body).unseen);
    // A page that is seen waits for news, and there is none.
    if (!asked.at(-1)) await new Promise(() => {});
    return Response.json({ events: [], version: 1, after: 0, indexes: 0 });
  });
  const session = { view: "vw_1", epoch: () => 0, receive: async () => {} };
  const none = () => {};
  stream(closed.signal, async () => {}, none, none, session, none);
  t.after(() => closed.abort());
  const settled = async () => {
    for (let i = 0; i < 100; i++) await new Promise((r) => setImmediate(r));
  };
  await settled();
  return { asked, settled };
}

test("a tab that nobody sees asks now and then, and at once when it is seen", async (t) => {
  const { asked, settled } = await asks(t, { hidden: true });
  assert.deepEqual(asked, [true]);
  t.mock.timers.tick(1900);
  await settled();
  assert.deepEqual(asked, [true, true]);
  document.hidden = false;
  document.dispatchEvent(new Event("visibilitychange"));
  await settled();
  assert.deepEqual(asked, [true, true, false]);
});

test("a hidden desktop window waits for news as one in view does", async (t) => {
  const { asked } = await asks(t, { hidden: true, userAgent: "Electron" });
  assert.deepEqual(asked, [false]);
});
