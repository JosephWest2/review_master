import assert from "node:assert/strict";
import { changeAndRead } from "./installation.mjs";
import { point } from "./navigation.mjs";
import { since } from "./responses.mjs";

export function noteReview({ agent }, repo) {
  return agent("submit", {
    repo,
    head: "HEAD",
    title: "Read file notes",
    mode: "non_blocking",
    items: [
      {
        id: "long",
        path: "counts.ts",
        note: `Check **counts** and [units](https://example.invalid/).\n\n${"- Compare totals.\n".repeat(24)}\n${"Words that go on beside the button of the note and past it, on to a second line. ".repeat(12)}\n\nSee [the manual](https://example.invalid/manual).`,
      },
      { id: "brief", path: "more.ts", note: "# Brief" },
      { id: "inline", path: "more.ts", note: "- Check `foo`" },
      { id: "fence", path: "more.ts", note: "```ts\nconst foo = 1;\n```" },
      { id: "table", path: "more.ts", note: "|A|B|\n|---|---|" },
      { id: "rows", path: "more.ts", note: "|A|B|\n|---|---|\n|1|2|" },
      { id: "quote", path: "locations.ts", note: "> # Heading" },
      { id: "small", path: "locations.ts", note: "- ###### Heading" },
      { id: "numbered", path: "locations.ts", note: "1. ##### Heading" },
      { id: "list", path: "uses.ts", note: "1. > ## Nested **title**" },
      { id: "multi", path: "range.ts", note: "> # Heading\n>\n> More text" },
      { id: "wrap", path: "extra.ts", note: `**Read** ${"carefully ".repeat(4)}here.` },
      // Longer than a list carries parsed.
      { id: "huge", path: "extra.ts", note: `**Long** ${"note ".repeat(8000)}` },
    ],
  });
}

export async function fileNotes(page, review, window) {
  const original = window ? await window.evaluate((w) => w.getContentSize()) : page.viewportSize();
  const resize = (width, height = 670) =>
    window
      ? window.evaluate((w, size) => w.setContentSize(...size), [width, height])
      : page.setViewportSize({ width, height });
  const bar = page.locator(".note");
  const toggle = page.locator(".noteFrame > button");
  const open = (id) => page.locator(`[data-item="${id}"] .itemLink`).click();
  const folded = () => page.getByRole("button", { name: "Expand", expanded: false }).waitFor();
  const expanded = () => page.getByRole("button", { name: "Collapse", expanded: true }).waitFor();
  const fits = () => toggle.waitFor({ state: "detached" });
  const code = page.locator(".code");
  const position = () =>
    bar
      .locator("p")
      .first()
      .evaluate((p) => {
        const ink = document.createRange();
        ink.selectNodeContents(p.firstChild);
        const code = document.querySelector(".code");
        const { top } = code.getBoundingClientRect();
        return [ink.getBoundingClientRect().top, code.scrollTop, top];
      });

  try {
    await resize(1240);
    await page.goto(review.items[0].url);
    await bar.locator("strong").waitFor();
    assert.ok(
      await bar.evaluate((note) => {
        const bounds = (selector) => document.querySelector(selector).getBoundingClientRect();
        const path = bounds(".path");
        return (
          bounds(".toolbar h1").bottom <= path.top &&
          bounds('[aria-label="Compare with"]').bottom <= path.top &&
          note.getBoundingClientRect().left >= path.right &&
          parseFloat(getComputedStyle(note).fontSize) >=
            parseFloat(getComputedStyle(document.body).fontSize)
        );
      }),
      "the title and commits precede the path, with a readable note on the right",
    );
    await expanded();
    await toggle.click();
    await folded();
    await code.locator(".source").first().waitFor();
    await code.evaluate((el) => {
      el.scrollTop = 800;
    });
    const before = await position();
    assert.ok(before[1] > 0);
    const text = bar.locator("strong");
    const box = await text.boundingBox();
    await page.mouse.move(box.x + 1, box.y + box.height / 2);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width - 1, box.y + box.height / 2, { steps: 5 });
    await page.mouse.up();
    assert.equal(await page.evaluate(() => getSelection().toString()), "counts");
    await folded();
    // A link opens outside the app, and the note stays as it is.
    const link = bar.getByRole("link", { name: "units (https://example.invalid/)" });
    const opened = window ? undefined : page.context().waitForEvent("page");
    if (window) await window.evaluate(() => globalThis.links.splice(0));
    else await page.context().route("https://example.invalid/", (route) => route.fulfill());
    await link.click();
    if (window) {
      const links = () => window.evaluate(() => globalThis.links);
      for (let n = 0; n < 50 && !(await links()).length; n++) await page.waitForTimeout(20);
      assert.deepEqual(await links(), ["https://example.invalid/"]);
    } else {
      const tab = await opened;
      await tab.waitForURL("https://example.invalid/");
      await tab.close();
      await page.bringToFront();
      await page.context().unroute("https://example.invalid/");
    }
    await folded();
    // The keyboard can reach one that is out of view. The note opens, and shows it.
    const inView = async (name) => {
      await expanded();
      await page.evaluate(
        () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
      );
      const [focused, box, links] = await bar.evaluate((note) => {
        const { top, bottom } = note.getBoundingClientRect();
        const lines = [...document.activeElement.getClientRects()];
        return [
          document.activeElement.textContent,
          [top, bottom],
          lines.map((r) => [r.top, r.bottom]),
        ];
      });
      assert.equal(focused, name);
      for (const [top, bottom] of links)
        assert.ok(top >= box[0] && bottom <= box[1], `${name} is at ${top}, the note at ${box}`);
    };
    await toggle.focus();
    await page.keyboard.press("Shift+Tab");
    await inView("the manual (https://example.invalid/manual)");
    // From the other side, after the note was read to its end.
    await toggle.press("End");
    await page.waitForFunction(() => {
      const note = document.querySelector(".note");
      return note.scrollTop > 0 && note.scrollTop + note.clientHeight >= note.scrollHeight - 1;
    });
    await toggle.press("Enter");
    await folded();
    await bar.evaluate((note) => {
      const controls = [...document.querySelectorAll("button, select, input, a[href]")];
      controls
        .filter((el) => note.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_PRECEDING)
        .filter((el) => !el.disabled && el.checkVisibility())
        .at(-1)
        .focus();
    });
    await page.keyboard.press("Tab");
    await inView("units (https://example.invalid/)");
    await toggle.click();
    await folded();
    await text.click();
    await expanded();
    // Its text comes below the title bar. The code stays.
    assert.deepEqual((await position()).slice(1), before.slice(1));
    // A click in the open card is for its text. Only the button and the keys close it.
    const word = bar.locator("li").nth(2);
    const marked = () => page.evaluate(() => getSelection().toString().trim());
    await word.dblclick({ position: { x: 12, y: 8 } });
    assert.equal(await marked(), "Compare");
    if (process.env.RVW_TEST_XVFB === "1") {
      await page.keyboard.press("Control+c");
      await page.evaluate(() =>
        document.body.appendChild(document.createElement("textarea")).focus(),
      );
      await page.keyboard.press("Control+v");
      assert.equal(await page.evaluate(() => document.activeElement.value.trim()), "Compare");
      await page.evaluate(() => document.activeElement.remove());
    }
    await expanded();
    await page.evaluate(() => getSelection().removeAllRanges());
    // Beside the edge that resizes it.
    const padding = { position: { x: 6, y: 3 } };
    await bar.click(padding);
    await expanded();
    await page.keyboard.press("Escape");
    await folded();
    assert.deepEqual(await position(), before);
    // A double click on the closed one opens it too.
    await text.dblclick();
    await expanded();
    assert.equal(await page.locator(".noteFrame.moved").count(), 0);
    await page.keyboard.press("Escape");
    await folded();
    // It opens in the next frame.
    await bar.click(padding);
    await page.evaluate(() => new Promise(requestAnimationFrame));
    assert.ok(await bar.evaluate((el) => el.classList.contains("expanded")));
    // A list opened from a name lies over the card, and closes before it.
    await code.evaluate((el) => {
      el.scrollTop = 0;
    });
    const list = page.locator(".navigationResults.popover");
    for (const key of ["Escape", "q"]) {
      await point(page, "function countCalls", "countCalls");
      await page.keyboard.press("w");
      const close = list.getByRole("button", { name: "Close locations" });
      await close.waitFor();
      assert.ok(
        await list.evaluate((list) => {
          const [a, b] = [list, document.querySelector(".note.expanded")].map((el) =>
            el.getBoundingClientRect(),
          );
          const [x, y] = [Math.max(a.left, b.left) + 9, Math.max(a.top, b.top) + 9];
          const both = x < Math.min(a.right, b.right) && y < Math.min(a.bottom, b.bottom);
          return both && list.contains(document.elementFromPoint(x, y));
        }),
        "the card covers the list, or they are apart",
      );
      await page.keyboard.press(key);
      await list.waitFor({ state: "detached" });
      await expanded();
      await page.keyboard.press(key);
      await folded();
      await bar.click(padding);
      await expanded();
    }
    // With the pointer on the card that goes first, also under a list.
    await point(page, "function countCalls", "countCalls");
    await page.keyboard.press("w");
    await list.locator(".results button").first().waitFor();
    await bar.hover(padding);
    await page.locator(".noteFrame[data-foremost]").waitFor();
    await page.keyboard.press("q");
    await folded();
    assert.equal(await list.count(), 1);
    await page.keyboard.press("q");
    await list.waitFor({ state: "detached" });
    await bar.click(padding);
    await expanded();
    // Find and a second pane would be under the card, which closes for them.
    await page.keyboard.press("Control+f");
    await folded();
    await page.keyboard.press("Escape");
    await bar.click(padding);
    await expanded();
    await point(page, "function countCalls", "countCalls");
    await page.keyboard.press("v");
    const pane = page.locator(".secondPane");
    await pane.locator(".code .row").first().waitFor();
    await folded();
    await page.keyboard.press("q");
    await pane.waitFor({ state: "detached" });
    // A card that opens by itself comes behind the pane that a person opened before.
    await changeAndRead(page, { "viewer.second_pane": "bottom" });
    for (const first of ["newest", "pointed"]) {
      await changeAndRead(page, { "viewer.close_first": first });
      await point(page, "function countCalls", "countCalls");
      await page.keyboard.press("v");
      await pane.locator(".code .row").first().waitFor();
      await pane.locator(".code").hover();
      await page.keyboard.press("j");
      await fits();
      await page.keyboard.press("k");
      await expanded();
      await page.keyboard.press("q");
      await pane.waitFor({ state: "detached" });
      await expanded();
      await page.keyboard.press("q");
      await folded();
    }
    await changeAndRead(page, { "viewer.second_pane": "auto" });
    await bar.click(padding);
    await expanded();
    await code.evaluate((el, top) => {
      el.scrollTop = top;
    }, before[1]);
    // From the button, the keys scroll the note instead of the code. Press only
    // one: Chrome drops a key that comes just as another's smooth scroll ends.
    await toggle.press("End");
    await page.waitForFunction(() => {
      const note = document.querySelector(".note");
      return note.scrollTop + note.clientHeight >= note.scrollHeight - 1;
    });
    assert.ok(await toggle.evaluate((el) => el === document.activeElement));
    assert.equal(await code.evaluate((el) => el.scrollTop), before[1]);
    // A key that the note has no use for is left to its command. So are all of
    // them when only rounding makes the note too tall.
    const left = () => {
      window.addEventListener("keydown", (e) => (window.left = e.defaultPrevented), { once: true });
    };
    await page.evaluate(left);
    await page.keyboard.press("ArrowRight");
    assert.equal(await page.evaluate(() => window.left), true);
    // Measure it while it scrolls. The text wraps less without a scroll bar.
    await bar.evaluate((note) => {
      note.style.height = `${note.scrollHeight - 2}px`;
      note.style.maxHeight = "none";
    });
    await toggle.focus();
    await page.evaluate(left);
    await page.keyboard.press("ArrowDown");
    assert.equal(await page.evaluate(() => window.left), true);
    await bar.evaluate((note) => note.removeAttribute("style"));
    await code.evaluate((el, top) => {
      el.scrollTop = top;
    }, before[1]);
    await toggle.click();
    await folded();
    assert.deepEqual(await position(), before);
    await toggle.press("Enter");
    await expanded();
    await page.keyboard.press("Space");
    await folded();
    await toggle.click();
    await expanded();
    // A note comes with its list. Hold every request back, the file's included.
    const held = async (id) => {
      const release = Promise.withResolvers();
      const hold = async (route) => {
        await release.promise;
        await route.continue().catch(() => {});
      };
      await page.route("**/owner/**", hold);
      try {
        await open(id);
        return await page.evaluate(place);
      } finally {
        release.resolve();
        await page.unroute("**/owner/**", hold);
      }
    };
    const place = () => {
      const note = document.querySelector(".note");
      const { x, y, width, height } = note.getBoundingClientRect();
      const text = note.querySelector(".markdown")?.textContent.trim().slice(0, 14);
      return { text, x, y, width, height };
    };
    const source = await held("huge");
    assert.equal(source.text, "**Long** note ", "a note past the allowance shows its text");
    await bar.locator("strong").waitFor();
    assert.deepEqual({ ...(await page.evaluate(place)), text: source.text }, source);
    const shown = await held("fence");
    assert.equal(shown.text, "const foo = 1;", "the note is there before any reply");
    await page.locator('.code[aria-label="more.ts"] .source').first().waitFor();
    const coloured = bar.locator("pre span[class]").first();
    await coloured.waitFor();
    assert.deepEqual(await page.evaluate(place), shown, "the note stays put as the rest arrives");
    // Checking an entry off loads the list again. The note on screen stays.
    const painted = await coloured.elementHandle();
    const read = '[data-item="fence"] input';
    const was = await page.locator(read).isChecked();
    const refreshed = page.waitForResponse(
      async (r) => r.url().endsWith("/owner/get_review") && !!(await r.json()).checks.fence !== was,
    );
    await page.locator(read).click();
    await refreshed;
    await page.evaluate(() => new Promise(requestAnimationFrame));
    assert.equal(await page.locator(read).isChecked(), !was);
    assert.ok(await painted.evaluate((el) => el.isConnected), "a refresh keeps the note");
    await open("brief");
    await bar.locator("h1").waitFor();
    await fits();
    await bar.click(padding);
    assert.equal(await bar.evaluate((el) => el.classList.contains("expanded")), false);
    await open("long");
    await expanded();
    for (const [id, selector] of [
      ["quote", "blockquote h1"],
      ["small", "li h6"],
      ["numbered", "li h5"],
      ["list", "li blockquote h2"],
      ["multi", "blockquote h1"],
    ]) {
      await open(id);
      const heading = bar.locator(selector);
      await heading.waitFor();
      const bounds = () =>
        heading.evaluate((el) => {
          const line = el.getBoundingClientRect();
          const body = el.closest(".markdown").getBoundingClientRect();
          return [line.top, line.bottom, body.bottom];
        });
      const [, bottom, clip] = await bounds();
      assert.ok(bottom <= clip + 0.1, `${id} heading ends at ${bottom}, clipped at ${clip}`);
      await fits();
    }
    // At 80% native zoom the outer table borders alone can trigger
    // Expand. Exercise the same rounding even on high-density displays.
    await open("table");
    const table = bar.locator("table");
    await table.waitFor();
    await fits();
    await table.evaluate((el) => {
      el.style.borderWidth = "2px";
    });
    await resize(1200);
    await page.waitForFunction(() => innerWidth === 1200);
    await fits();
    await resize(1240);
    await open("rows");
    await table.locator("tr").nth(1).waitFor();
    await expanded();
    // A note that a person opened is open for the next entries too, and leaves the page
    // keys to the code there.
    await open("long");
    await expanded();
    for (const shown of [folded, expanded]) {
      await page.keyboard.press("Shift+n");
      await shown();
    }
    await page.keyboard.press("j");
    await fits();
    await page.keyboard.press("k");
    await expanded();
    await page.locator('.code[aria-label="counts.ts"] .source').first().waitFor();
    const active = () => document.querySelector(".code .row.active")?.id;
    const stood = await page.evaluate(active);
    await page.keyboard.press("PageDown");
    await page.waitForFunction(
      (row) => document.querySelector(".code .row.active")?.id !== row,
      stood,
    );
    assert.equal(await bar.evaluate((el) => el.scrollTop), 0);
    await open("inline");
    const inline = bar.locator("li code");
    await inline.waitFor();
    await fits();
    // Reproduce the slightly taller inline font metrics seen at 90% zoom
    // even when the host's default monospace font has the same baseline.
    await inline.evaluate((el) => {
      const line = parseFloat(getComputedStyle(el.closest("li")).lineHeight);
      el.style.lineHeight = `${Math.ceil(line) + 1}px`;
    });
    await resize(1200);
    await page.waitForFunction(() => innerWidth === 1200);
    await bar.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
    );
    assert.equal(await toggle.count(), 0, "a single line with inline code still fits");
    // Leave room for wider UI fonts before measuring the unwrapped text.
    await resize(1440);
    // Load again, so that only this entry can have read the next one's note.
    const ahead = page.waitForResponse("**/owner/markdown");
    await page.goto(review.items.at(-2).url);
    await bar.locator("strong").filter({ hasText: "Read" }).waitFor();
    await fits();
    await (await ahead).finished();
    assert.equal((await held("huge")).text, "Long note note", "a nearby note is parsed ahead");
    await open("wrap");
    await bar.locator("strong").filter({ hasText: "Read" }).waitFor();

    // Choose a width where the note fits only if it gets the button's space.
    const width = await bar.evaluate((el) => {
      const range = document.createRange();
      range.selectNodeContents(el.querySelector("p"));
      return (
        Math.ceil(
          range.getBoundingClientRect().width + 2 * parseFloat(getComputedStyle(el).paddingLeft),
        ) + 8
      );
    });
    await resize(320);
    await folded();
    await resize(width);
    await fits();
    await page.evaluate(() => {
      document.documentElement.style.setProperty("zoom", "125%", "important");
    });
    await folded();
    const zoomed = await position();
    await toggle.click();
    await expanded();
    assert.deepEqual((await position()).slice(1), zoomed.slice(1));
    await page.evaluate(() => {
      document.documentElement.style.zoom = "";
    });
    await fits();
    // It is open still where it does not fit again.
    await resize(320);
    await expanded();
  } finally {
    await resize(...(window ? original : [original.width, original.height]));
  }
}

// An entry with old lines brings the review's own comparison. The review is
// there already, so its note does not wait for another answer.
export async function noteFromAnotherComparison(page, repo, { agent }) {
  const path = "selection-changes.txt";
  const { review_id, url } = agent("submit", {
    repo,
    base: "HEAD~1",
    head: "HEAD",
    mode: "non_blocking",
    items: [
      { id: "new", path, note: "New lines" },
      { id: "old", path, base_lines: [[102, 102]], note: "Old lines" },
    ],
  });
  agent("revise", { review_id, head: "HEAD", notes: "Again" });
  const compared = page.getByRole("button", { name: "Compare with", exact: true });
  const note = (text) => page.locator(".note").getByText(text).waitFor();
  await page.goto(url);
  await note("New lines");
  await since(page, 1);
  await compared.getByText("Revision 1").waitFor();
  await page.locator(".code .source").first().waitFor();
  const release = Promise.withResolvers();
  await page.route("**/owner/get_review", (route) => release.promise.then(() => route.continue()));
  try {
    await page.locator('[data-item="old"] .itemLink').click();
    await note("Old lines");
    await compared.getByText("Revision 1").waitFor({ state: "detached" });
  } finally {
    release.resolve();
    await page.unrouteAll({ behavior: "wait" });
  }
  agent("withdraw", { review_id });
}
