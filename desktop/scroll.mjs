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

  async function move(delta, steps, edge) {
    await code.evaluate(
      async (el, { delta, steps, edge }) => {
        const line = parseFloat(getComputedStyle(el).lineHeight);
        // Model continuous 60 Hz motion even if a busy runner pauses for
        // over 100 ms between frames. Keep real scroll events and rendering.
        let now = performance.now();
        performance.now = () => now;
        try {
          for (let step = 0; step < steps; step++) {
            now += 1000 / 60;
            const before = el.scrollTop;
            el.scrollTop += delta;
            await new Promise(requestAnimationFrame);
            if (el.scrollTop !== before + delta) throw Error("Scroll did not advance");
            const first = Math.floor(el.scrollTop / line);
            const last = Math.floor((el.scrollTop + el.clientHeight - 1) / line);
            for (let i = first; i <= last; i++) {
              const source = document.getElementById(`row-${i}`)?.querySelector(".source");
              if (source?.textContent !== `Line ${i + 1}`) throw Error(`Wrong or missing row ${i}`);
            }
            if (el.querySelectorAll(".row").length > 62) throw Error("Too many mounted rows");
            if (edge !== undefined && document.getElementById(`row-${edge}`)) return;
          }
          if (edge !== undefined) throw Error(`Did not reach row ${edge}`);
        } finally {
          delete performance.now;
        }
      },
      { delta, steps, edge },
    );
  }

  async function scroll(delta, movements, edge) {
    const match = "**/owner/file_rows";
    let held;
    const pause = (route) => {
      held = route;
    };
    await page.route(match, pause, { times: 1 });
    try {
      // Stop at the expected lead. Waiting for the request here costs no
      // further movements, however long the driver takes to observe it.
      const [request] = await Promise.all([
        page.waitForRequest(match),
        move(delta, edge === undefined ? 1 : 100, edge),
      ]);
      await move(delta, movements);
      assert.equal(held?.request(), request, "Expected to hold the requested page");
      return request.postDataJSON().offset;
    } finally {
      await held?.continue();
      await page.unroute(match, pause);
    }
  }

  // The initial 96 rows and one follow-up cover rows 0..479. Withhold
  // the next page from the first movement, before travel reaches two screens.
  await jump(55);
  await code.locator("#row-96").waitFor();
  assert.equal(await scroll(180, 30), 480);
  await jump(480);

  // See both intervening pages rendered before starting a fresh run.
  // From row 480 it takes more than two screens to mount row 864.
  // At that point the 768-row lead should reach the next gap at 1632.
  await jump(864);
  await jump(1248);
  await jump(480);
  assert.equal(await scroll(180, 72, 1632 - 768), 1632);
  await jump(1632);

  // Jump across an uncached region. Only 128 extra rows precede the window.
  await jump(11000);
  const previous = await scroll(-180, 10);
  assert.ok(previous > 480 && previous < 11000 - 128);
  await jump(previous);
}
