import assert from "node:assert/strict";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

test("only a page made of other parts is another page", async (t) => {
  const page = (script, style) =>
    `<script src="/assets/${script}"></script><link href="/assets/${style}">`;
  const element = (name, value) => ({
    getAttribute: (asked) => (asked === name ? value : null),
  });
  globalThis.document = {
    querySelectorAll: () => [
      element("src", "/assets/index-a.js"),
      element("href", "/assets/index-b.css"),
    ],
  };
  t.after(() => delete globalThis.document);
  const vite = await createServer({
    root: fileURLToPath(new URL("..", import.meta.url)),
    logLevel: "error",
    server: { middlewareMode: true, ws: false },
  });
  t.after(() => vite.close());
  const { outdated } = await vite.ssrLoadModule("/src/outdated.ts");
  let answer;
  t.mock.method(globalThis, "fetch", async () => answer);
  for (const [expected, body, status] of [
    [false, page("index-a.js", "index-b.css"), 200],
    [true, page("index-c.js", "index-b.css"), 200],
    [true, page("index-a.js", "index-c.css"), 200],
    [false, "The daemon is stopping", 503],
  ]) {
    answer = new Response(body, { status });
    assert.equal(await outdated(), expected, body);
  }
});
