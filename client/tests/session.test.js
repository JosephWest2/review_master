import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:http";
import { test } from "node:test";
import { owner, pair, settingsEvents } from "../public/session.js";

test("the ticket leaves history before pairing and the session stays on its port", async (t) => {
  const listen = async (handler) => {
    const server = createServer(handler).listen(0, "127.0.0.1");
    await once(server, "listening");
    t.after(() => server.close());
    return `http://127.0.0.1:${server.address().port}`;
  };
  const otherRequests = [];
  const other = await listen((req, res) => {
    otherRequests.push(req.headers);
    res.end();
  });
  const origin = await listen(async (req, res) => {
    assert.equal(req.headers.cookie, undefined);
    if (req.url === "/pair") {
      assert.equal(location.hash, "");
      assert.equal(req.headers["x-rvw-browser"], undefined);
      let body = "";
      for await (const chunk of req) body += chunk;
      assert.equal(body, "ticket");
      res.end(JSON.stringify({ session: "credential" }));
    } else {
      assert.equal(req.headers["x-rvw-browser"], "credential");
      res.writeHead(307, { Location: other });
      res.end();
    }
  });
  const storage = new Map();
  let destination;
  const request = globalThis.fetch;
  t.mock.method(globalThis, "fetch", (url, init) => {
    assert.equal(init.mode, "same-origin");
    assert.equal(init.credentials, "omit");
    return request(new URL(url, origin), init);
  });
  globalThis.localStorage = {
    setItem: (k, v) => storage.set(k, v),
    getItem: (k) => storage.get(k),
  };
  globalThis.location = {
    hash: "#ticket/rv_a",
    replace: (url) => {
      destination = url;
    },
  };
  globalThis.history = {
    replaceState: (_state, _title, url) => {
      assert.equal(url, "/pair");
      location.hash = "";
    },
  };
  await pair();
  assert.equal(destination, "/r/rv_a");
  location.hash = "#ticket/rv_a?stylesheet=off";
  await pair();
  assert.equal(destination, "/r/rv_a?stylesheet=off");
  await assert.rejects(owner("respond", {}), /fetch failed/);
  await request(other);
  assert.equal(otherRequests.length, 1);
  assert.equal(otherRequests[0].cookie, undefined);
  assert.equal(otherRequests[0]["x-rvw-browser"], undefined);
});

test("settings events resume after the last notice", async (t) => {
  globalThis.localStorage = { getItem: () => "session" };
  const after = [];
  t.mock.method(globalThis, "fetch", async (url, init) => {
    assert.equal(url, "/owner/settings_events");
    assert.equal(init.headers["X-Rvw-Browser"], "session");
    after.push(JSON.parse(init.body).after);
    const events =
      after.length === 1
        ? []
        : [{ name: "settings.changed", id: after.length }];
    return Response.json({ events });
  });
  const stream = settingsEvents();
  assert.equal((await stream.next()).value.id, 2);
  assert.equal((await stream.next()).value.id, 3);
  assert.deepEqual(after, [0, 0, 2]);
  await stream.return();
});
