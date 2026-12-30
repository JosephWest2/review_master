import assert from "node:assert/strict";
import { test } from "node:test";
import { load } from "./load.js";

// What the page asks for news, and what ends its wait.
async function asks(t, { userAgent = "Chrome", hidden, daemon = { run: 1 } }) {
  const storage = { getItem: () => "credential", setItem() {} };
  const globals = {
    document: Object.assign(new EventTarget(), { hidden }),
    localStorage: storage,
    sessionStorage: { ...storage, getItem: () => "0" },
    navigator: { userAgent, platform: "Linux" },
  };
  for (const [name, value] of Object.entries(globals))
    Object.defineProperty(globalThis, name, { value, configurable: true });
  const { stream, listening } = await load("events.ts");
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const asked = [];
  const closed = new AbortController();
  t.mock.method(globalThis, "fetch", async (_, { body }) => {
    asked.push(JSON.parse(body).unseen);
    // A page that is seen waits for news. There is none until the daemon ends.
    if (!asked.at(-1) && !daemon.ends) await new Promise(() => {});
    if (daemon.ends) {
      daemon.ends = false;
      throw new TypeError("Failed to fetch");
    }
    const { run, shows = [], build, listening } = daemon;
    const news = { events: [], after: 0, indexes: 0 };
    const show = shows.shift();
    const version = run ?? 9;
    return Response.json({ ...news, version, run, show, build, listening });
  });
  const session = { view: "vw_1", epoch: () => 0, receive: async () => {} };
  const none = () => {};
  const said = [];
  const refresh = async () => said.push("refreshed");
  const connection = (message) => said.push(message);
  const builds = [];
  const build = (state, restarted) => builds.push([state, restarted]);
  stream(closed.signal, refresh, none, connection, session, none, build);
  t.after(() => closed.abort());
  const settled = async () => {
    for (let i = 0; i < 100; i++) await new Promise((r) => setImmediate(r));
  };
  await settled();
  return { asked, said, builds, settled, listening };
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

test("a hidden tab takes every show that waits, one after the other", async (t) => {
  const daemon = { run: 1, shows: [{ seq: 1 }, { seq: 2 }] };
  const { asked } = await asks(t, { hidden: true, daemon });
  assert.deepEqual(asked, [true, true, true]);
});

test("a hidden desktop window waits for news as one in view does", async (t) => {
  const { asked } = await asks(t, { hidden: true, userAgent: "Electron" });
  assert.deepEqual(asked, [false]);
});

test("a hidden tab reconnects to a daemon that took the place of its own", async (t) => {
  const lost = "Connection lost. Reconnecting…";
  const daemon = { run: 1 };
  const { said, builds, settled } = await asks(t, { hidden: true, daemon });
  const news = async (run, ends) => {
    Object.assign(daemon, { run, ends });
    said.length = 0;
    for (const wait of [1900, 500]) {
      t.mock.timers.tick(wait);
      await settled();
    }
    return said;
  };
  assert.deepEqual(await news(1, false), [""]);
  // Once, also when a request failed. An older daemon does not name its run.
  for (const [run, ends] of [
    [2, false],
    [3, true],
    [undefined, false],
  ])
    assert.deepEqual(await news(run, ends), [lost, "refreshed", ""]);
  // What is said of builds comes once the new run knows the window.
  daemon.build = "one";
  await news(4, false);
  daemon.build = undefined;
  await news(5, false);
  builds.length = 0;
  daemon.build = "none";
  for (let i = 0; i < 2; i++) await news(5, false);
  assert.deepEqual(builds.slice(0, 2), [
    ["none", true],
    ["none", false],
  ]);
});

test("nobody knows who waits while the connection is lost", async (t) => {
  const waits = [["repo", "/repo"]];
  const daemon = { run: 1, listening: waits };
  const { listening, settled } = await asks(t, { hidden: true, daemon });
  assert.deepEqual(listening(), waits);
  daemon.ends = true;
  t.mock.timers.tick(1900);
  await settled();
  assert.equal(listening(), undefined);
  t.mock.timers.tick(250);
  await settled();
  assert.deepEqual(listening(), waits);
});
