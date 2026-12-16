import assert from "node:assert/strict";
import { unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Chrome's first request for a new tab belongs to the context. Intercept
// it before rendering any Markdown. Electron uses the installed shell stub.
export async function markdownLinks(page, root, { agent }, app) {
  const repo = join(root, "thread-test");
  const path = "links.md";
  const origin = new URL(page.url()).origin;
  const guide = "https://127.0.0.1/guide?q=one&lang=en#contributing";
  const stream = "http://127.0.0.1/stream/rust-analyzer";
  const long = `https://127.0.0.1/${"reference/".repeat(30)}`;
  writeFileSync(
    join(repo, path),
    [
      "# Read me",
      `[**Contributing**][guide] and [rust-analyzer zulip stream](${stream}).`,
      `[guide]: ${guide}`,
      "[relative](guide.md) [section](#part) [network](//127.0.0.1/other)",
      `[owner](${origin}/r/rv_2) [same](${origin.replace("127.0.0.1", "127.1")}/)`,
      "[bad port](https://127.0.0.1:99999/) [missing host](https:///127.0.0.1/)",
      "[credentials](https://name:password@127.0.0.1/) [script](javascript:run)",
      "[file](file:///tmp/test) [email](mailto:nobody@example.invalid) [data](data:,hi)",
      'See <a href="https://127.0.0.1/raw">raw</a> and ![image](https://127.0.0.1/image).',
      `[![badge](badge.png)](${guide}) ![[alt](${guide})](image.png)`,
      "Another paragraph.\n\n".repeat(35),
    ].join("\n\n"),
  );
  const review = agent("submit", {
    repo,
    mode: "non_blocking",
    head: "WORKTREE",
    title: "Markdown links",
    items: [
      { id: "visible", path, note: `[Notes](${guide})\n\nMore information.` },
      { id: "below", path, note: `Overview.\n\n[Manual](${stream})` },
      { id: "wrapped", path, note: `[**Details**](${long})` },
    ],
    options: [
      { id: "yes", label: "Continue", detail: `Read [more](${stream}).` },
      { id: "wait", label: "Wait" },
    ],
  });
  unlinkSync(join(repo, path));
  const context = page.context();
  const external = /^https?:\/\/127\.0\.0\.1\//;
  const requests = [];
  const intercept = (route) => {
    const req = route.request();
    requests.push([req.url(), req.headers().referer]);
    return route.fulfill({ contentType: "text/html", body: "Destination" });
  };
  if (app)
    await app.evaluate(() => {
      globalThis.links = [];
    });
  else await context.route(external, intercept);
  const opened = [];
  async function follow(link, url, keyboard = false) {
    assert.equal(await link.getAttribute("href"), url);
    const before = page.url();
    const tab = !app && context.waitForEvent("page", { timeout: 5000 });
    if (keyboard) await link.press("Enter");
    else await link.click();
    if (app) {
      opened.push(url);
      assert.deepEqual(await app.evaluate(() => globalThis.links), opened);
      assert.equal(app.windows().length, 1);
    } else {
      const target = await tab;
      await target.waitForLoadState();
      assert.equal(target.url(), url);
      assert.deepEqual(await target.evaluate(() => [window.opener, document.referrer]), [null, ""]);
      assert.deepEqual(requests.splice(0), [[url.split("#")[0], undefined]]);
      await target.close();
      await page.bringToFront();
    }
    assert.equal(page.url(), before);
  }
  try {
    await page.goto(review.items[0].url);
    const doc = page.locator(".document");
    const note = page.locator(".note");
    await doc.locator("strong").waitFor();
    await note.getByRole("button", { name: "Expand" }).waitFor();
    assert.deepEqual(await doc.getByRole("link").allTextContents(), [
      `Contributing (${guide})`,
      `rust-analyzer zulip stream (${stream})`,
    ]);
    assert.equal(await doc.locator("img, script").count(), 0);
    assert.match(await doc.textContent(), /relative \(guide.md\) section \(#part\) network/);
    assert.match(await doc.textContent(), /See raw and image\./);
    assert.deepEqual(app ? await app.evaluate(() => globalThis.links) : requests, []);
    const position = await doc.evaluate((el) => {
      el.scrollTop = 30;
      return el.scrollTop;
    });
    assert.ok(position > 0);
    await follow(doc.getByRole("link", { name: /Contributing/ }), guide);
    await follow(doc.getByRole("link", { name: /zulip stream/ }), stream, true);
    await follow(note.getByRole("link"), guide);
    // A single click on ordinary note text toggles the bar after 550 ms.
    await page.waitForTimeout(600);
    assert.equal(await note.locator("button").getAttribute("aria-expanded"), "false");
    assert.equal(await doc.evaluate((el) => el.scrollTop), position);
    await page.keyboard.press("r");
    const answer = page.locator("dialog .option").first();
    await follow(answer.getByRole("link"), stream);
    assert.equal(await answer.getAttribute("aria-pressed"), "false");
    await page.keyboard.press("Escape");

    // A folded note must not offer a link whose label or destination is clipped.
    const wrap = page.getByRole("button", { name: "Wrap lines" });
    const expand = note.getByRole("button", { name: "Expand" });
    for (const [item, url] of [
      [1, stream],
      [2, long],
    ]) {
      await page.goto(review.items[item].url);
      await expand.waitFor();
      await wrap.press("Tab");
      assert.ok(await expand.evaluate((el) => el === document.activeElement));
      await page.keyboard.press("Shift+Tab");
      assert.ok(await wrap.evaluate((el) => el === document.activeElement));
      if (item === 2) {
        await note.locator("strong").click();
        assert.deepEqual(
          app ? await app.evaluate(() => globalThis.links) : requests,
          app ? opened : [],
        );
      }
      await expand.click();
      await follow(note.getByRole("link"), url, true);
      await note.getByRole("button", { name: "Collapse" }).click();
      await expand.waitFor();
      assert.equal(await note.getByRole("link").count(), 0);
    }

    // Location previews elide text instead of wrapping it. A visible
    // label must not open a destination cut off by the end of the row.
    const destination = "https://127.0.0.1/guide";
    const reason = `Please read the [manual for the entire project](${destination}).`;
    agent("show", {
      review_id: review.review_id,
      title: reason,
      locations: [
        { path, lines: [1, 1], quote: "Read me", reason },
        {
          path,
          lines: [3, 3],
          quote: "Contributing",
          reason: `[Read](${destination}) before continuing with this example.`,
        },
      ],
    });
    const panel = page.locator(".locations");
    const title = panel.locator(".locationHeader .md-link");
    const rows = panel.locator(".agentPlace");
    const shorter = rows.nth(1).locator(".md-link");
    const constrain = async (width) => {
      await panel.evaluate((el, width) => {
        el.style.width = width;
      }, width);
      await page.evaluate(
        () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
      );
    };
    await shorter.waitFor();
    await constrain("600px");
    assert.equal(await title.getAttribute("href"), null);
    assert.equal(await rows.first().getByRole("link").count(), 0);
    await rows.first().press("Tab");
    assert.ok(await rows.nth(1).evaluate((row) => row === document.activeElement));
    await title.click({ position: { x: 4, y: 6 } });
    assert.deepEqual(
      app ? await app.evaluate(() => globalThis.links) : requests,
      app ? opened : [],
    );
    // An ellipsis for the trailing prose can paint over the last letters
    // even though the whole link's box fits. Compare the actual ink.
    const ink = await shorter.screenshot();
    await shorter.evaluate((link) => {
      link.parentElement.style.width = `${Math.ceil(link.getBoundingClientRect().width) + 1}px`;
    });
    assert.ok(ink.equals(await shorter.screenshot()), "truncation covered the URL");
    await shorter.evaluate((link) => {
      link.parentElement.style.width = "";
    });
    await follow(shorter, destination, true);
    await constrain("400px");
    assert.equal(await shorter.getAttribute("href"), null);
    await constrain("600px");
    await follow(shorter, destination);
    assert.equal(await panel.locator(".chosen").count(), 0);
    await rows
      .first()
      .locator(".md-link")
      .click({ position: { x: 4, y: 6 } });
    await panel.locator(".agentPlace.chosen").waitFor();
    assert.deepEqual(
      app ? await app.evaluate(() => globalThis.links) : requests,
      app ? opened : [],
    );
  } finally {
    if (!app) await context.unroute(external, intercept);
    agent("withdraw", { review_id: review.review_id });
  }
}
