import assert from "node:assert/strict";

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
        note: `Check **counts** and [units](https://example.invalid/).\n\n${"- Compare totals.\n".repeat(24)}`,
      },
      { id: "brief", path: "more.ts", note: "# Brief" },
      { id: "inline", path: "more.ts", note: "- Check `foo`" },
      { id: "table", path: "more.ts", note: "|A|B|\n|---|---|" },
      { id: "rows", path: "more.ts", note: "|A|B|\n|---|---|\n|1|2|" },
      { id: "quote", path: "locations.ts", note: "> # Heading" },
      { id: "small", path: "locations.ts", note: "- ###### Heading" },
      { id: "numbered", path: "locations.ts", note: "1. ##### Heading" },
      { id: "list", path: "uses.ts", note: "1. > ## Nested **title**" },
      { id: "multi", path: "range.ts", note: "> # Heading\n>\n> More text" },
      { id: "wrap", path: "extra.ts", note: `**Read** ${"carefully ".repeat(11)}here.` },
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
  const toggle = bar.locator("button");
  const open = (id) => page.locator(`[data-item="${id}"] .itemLink`).click();
  const folded = () => bar.getByRole("button", { name: "Expand", expanded: false }).waitFor();
  const expanded = () => bar.getByRole("button", { name: "Collapse", expanded: true }).waitFor();
  const fits = () => toggle.waitFor({ state: "detached" });
  const code = page.locator(".code");
  const position = () =>
    bar
      .locator("p")
      .first()
      .evaluate((p) => {
        const ink = document.createRange();
        ink.selectNodeContents(p.firstChild);
        return [ink.getBoundingClientRect().top, document.querySelector(".code").scrollTop];
      });

  try {
    await resize(1240);
    await page.goto(review.items[0].url);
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
    await bar.locator(".md-link").click();
    await folded();
    await text.click();
    await expanded();
    assert.deepEqual(await position(), before);
    // The first click of a double-click must leave the second on the same word.
    const word = bar.locator("li").nth(2);
    // Chromium still recognizes a second press at the same position
    // after 400 ms. A premature collapse would send it to the code below.
    await word.click({ position: { x: 12, y: 8 } });
    await page.waitForTimeout(400);
    await page.mouse.down({ clickCount: 2 });
    await page.mouse.up({ clickCount: 2 });
    assert.equal(await page.evaluate(() => getSelection().toString().trim()), "Compare");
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
    // The clipboard probe clears the selection on X11. Start the next
    // single-click test with the same selection state on every platform.
    await page.evaluate(() => getSelection().removeAllRanges());
    await word.click({ position: { x: 12, y: 8 } });
    await folded();
    await text.click();
    await expanded();
    const padding = { position: { x: 3, y: 3 } };
    await bar.click(padding);
    await folded();
    assert.deepEqual(await position(), before);
    await bar.click(padding);
    await expanded();
    assert.ok(
      await bar.evaluate((el) => {
        el.scrollTop = el.scrollHeight;
        return el.scrollTop > 0;
      }),
    );
    await toggle.click();
    await folded();
    assert.deepEqual(await position(), before);
    await toggle.press("Enter");
    await expanded();
    await page.keyboard.press("Space");
    await folded();
    await toggle.click();
    await expanded();
    await open("brief");
    await bar.locator("h1").waitFor();
    await fits();
    await bar.click(padding);
    assert.equal(await bar.evaluate((el) => el.classList.contains("expanded")), false);
    await open("long");
    await folded();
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
      const [top, bottom, clip] = await bounds();
      assert.ok(bottom <= clip + 0.1, `${id} heading ends at ${bottom}, clipped at ${clip}`);
      if (id === "multi") {
        await folded();
        await toggle.click();
        await expanded();
        assert.equal((await bounds())[0], top);
      } else {
        await fits();
      }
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
    await page.waitForFunction(() => {
      const note = document.querySelector(".note");
      return (
        parseFloat(note.style.getPropertyValue("--note-line")) + 0.1 >=
        note.querySelector("table").getBoundingClientRect().height
      );
    });
    await fits();
    await resize(1240);
    await open("rows");
    await table.locator("tr").nth(1).waitFor();
    await folded();
    await toggle.click();
    await expanded();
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
    await resize(1240);
    await open("wrap");
    await bar.locator("strong").filter({ hasText: "Read" }).waitFor();
    await fits();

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
    await resize(400);
    await folded();
    await resize(width);
    await fits();
    await page.evaluate(() => {
      document.documentElement.style.zoom = "125%";
    });
    await folded();
    const zoomed = await position();
    await toggle.click();
    await expanded();
    assert.deepEqual(await position(), zoomed);
    await page.evaluate(() => {
      document.documentElement.style.zoom = "";
    });
    await fits();
    await resize(400);
    await folded();

    // A newly loaded face can wrap the note without resizing the pane.
    // Give packaged Inter a predictable width change on every platform.
    await resize(width);
    await fits();
    await bar.locator("p").evaluate(async (p) => {
      await document.fonts.ready;
      await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
      const url = document.querySelector('link[rel="preload"][as="font"]').href;
      const face = new FontFace("WideInter", `url("${url}")`, { sizeAdjust: "120%" });
      document.fonts.add(face);
      p.style.fontFamily = "WideInter, var(--sans)";
      await face.load();
      await document.fonts.ready;
    });
    assert.equal(await toggle.count(), 1, "a font that wraps the note should reveal Expand");
    await toggle.click();
    await expanded();
  } finally {
    await resize(...(window ? original : [original.width, original.height]));
  }
}
