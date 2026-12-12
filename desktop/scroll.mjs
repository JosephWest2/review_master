import assert from "node:assert/strict";

// Delay a page by scroll movements, independent of network speed and refresh rate.
export async function latePage(page, { repo, put, agent }) {
  const path = "scroll.txt";
  put(path, Array.from({ length: 20000 }, (_, i) => `Line ${i + 1}\n`).join(""));
  const receipt = agent("submit", {
    repo,
    head: "WORKTREE",
    mode: "non_blocking",
    items: [{ path }],
  });
  await page.goto(receipt.url);
  const code = page.locator(".code");
  await code.locator("#row-0").waitFor();
  if (await code.evaluate((el) => el.classList.contains("wrap"))) await page.keyboard.press("y");
  await page.locator(".code:not(.wrap) #row-0").waitFor();

  async function jump(row) {
    await code.evaluate((el, row) => {
      el.scrollTop = row * parseFloat(getComputedStyle(el).lineHeight);
    }, row);
    await code
      .locator(`#row-${row} .source`)
      .filter({ hasText: `Line ${row + 1}` })
      .waitFor();
  }

  async function scroll(delta, movements, from = 97) {
    let held;
    const pause = async (route) => {
      const { offset } = route.request().postDataJSON();
      if (offset >= from && !held) held = route;
      else await route.continue();
    };
    await page.route("**/owner/file_rows", pause);
    try {
      const step = () =>
        code.evaluate(async (el, delta) => {
          el.scrollTop += delta;
          await new Promise(requestAnimationFrame);
          const line = parseFloat(getComputedStyle(el).lineHeight);
          const first = Math.floor(el.scrollTop / line);
          const last = Math.floor((el.scrollTop + el.clientHeight - 1) / line);
          for (let i = first; i <= last; i++) {
            if (!document.getElementById(`row-${i}`)) throw Error(`Missing visible row ${i}`);
          }
          return el.querySelectorAll(".row").length;
        }, delta);
      for (let i = 0; i < 100 && !held; i++) await step();
      assert.ok(held, "Expected a request for the next page");
      for (let i = 0; i < movements; i++) assert.ok((await step()) <= 62);
    } finally {
      await held?.continue();
      await page.unroute("**/owner/file_rows", pause);
    }
    return held.request().postDataJSON().offset;
  }

  // The initial 96 rows and one follow-up cover rows 0..479. Withhold
  // the next page for 30 movements (500 ms at 60 Hz), then cross into it.
  await jump(55);
  await code.locator("#row-96").waitFor();
  assert.equal(await scroll(180, 30), 480);
  await jump(480);

  // Keep moving across two more pages. Delay a later request by 72
  // movements (1.2 s at 60 Hz), longer than a single page takes to cross.
  assert.equal(await scroll(180, 72, 1632), 1632);
  await jump(1632);

  // Jump across an uncached region. Only 128 extra rows precede the window.
  await jump(11000);
  const previous = await scroll(-180, 10);
  assert.ok(previous > 480 && previous < 11000 - 128);
  await jump(previous);
}
