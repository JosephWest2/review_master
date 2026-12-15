import assert from "node:assert/strict";
import { unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Hold the real renderer just before it decodes each drawing. The frame
// has an opaque origin, so release it through Playwright from the test.
function holdDecode() {
  if (location.pathname !== "/diagram.html") return;
  const decode = HTMLImageElement.prototype.decode;
  HTMLImageElement.prototype.decode = async function () {
    await new Promise((resolve) => {
      window.releaseDrawing = resolve;
      document.body.dataset.decoding = "";
    });
    delete document.body.dataset.decoding;
    return decode.call(this);
  };
}

// Advance long timeouts only in the reader. Pausing the entire browser
// context would also freeze timers inside Mermaid during layout.
function controlDeadlines() {
  if (window !== top) return;
  const { setTimeout, clearTimeout } = window;
  const timers = new Map();
  let now = 0;
  let id = 0;
  window.setTimeout = (fn, delay, ...args) => {
    if (delay === undefined || delay < 1000) return setTimeout(fn, delay, ...args);
    timers.set(--id, { at: now + delay, run: () => fn(...args) });
    return id;
  };
  window.clearTimeout = (key) => {
    if (!timers.delete(key)) clearTimeout(key);
  };
  window.advanceDeadlines = (ms) => {
    now += ms;
    for (const [key, timer] of timers) {
      if (timer.at > now) continue;
      timers.delete(key);
      timer.run();
    }
  };
}

export async function diagramDeadlines(page, root, { agent }) {
  const repo = join(root, "thread-test");
  const path = "deadlines.md";
  const sources = ["flowchart LR\nA --> B\n", "sequenceDiagram\nA->>B: Ready?\n"];
  writeFileSync(join(repo, path), sources.map((s) => `~~~mermaid\n${s}~~~`).join("\n\n"));
  const review = agent("submit", {
    repo,
    mode: "non_blocking",
    head: "WORKTREE",
    items: [{ path }],
  });
  unlinkSync(join(repo, path));
  const frame = page.locator(".diagram-frame");
  const decoding = frame.contentFrame().locator("body[data-decoding]");
  const drawings = page.locator(".document .md-diagram canvas");
  const pending = () => decoding.waitFor({ state: "attached", timeout: 20_000 });
  const advance = (ms) => page.evaluate((delay) => window.advanceDeadlines(delay), ms);
  const expire = async (stage) => {
    const current = await frame.elementHandle();
    const attached = () => current.evaluate((node) => node.isConnected);
    await advance(4999);
    assert.ok(await attached(), `${stage} timed out early`);
    await advance(1);
    assert.ok(!(await attached()), `${stage} did not time out`);
  };
  const load = async () => {
    const request = Promise.withResolvers();
    await page.route("**/diagram.html", (route) => request.resolve(route), { times: 1 });
    await page.goto(review.items[0].url, { waitUntil: "domcontentloaded" });
    return request.promise;
  };
  try {
    await page.addInitScript(holdDecode);
    await page.addInitScript(controlDeadlines);

    // Whichever diagram starts first must survive 5210 ms in total.
    const cold = await load();
    const renderer = await frame.elementHandle();
    await advance(3580);
    await cold.continue();
    for (let i = 0; i < sources.length; i++) {
      await pending();
      await advance(1630);
      assert.ok(
        await renderer.evaluate((node) => node.isConnected),
        "loading consumed the drawing allowance",
      );
      await decoding.evaluate(() => window.releaseDrawing());
      await drawings.nth(i).waitFor();
    }

    // Never release the first load or the next drawing. Each deadline
    // must discard its frame, leaving the original fences readable.
    const stalled = await load();
    await expire("load");
    await stalled.abort();
    await pending();
    await expire("drawing");
    assert.equal(await frame.count(), 0);
    assert.equal(await drawings.count(), 0);
    const fallback = page.locator(".document pre:visible");
    assert.deepEqual(await fallback.allTextContents(), sources);
  } finally {
    agent("withdraw", { review_id: review.review_id });
  }
}
