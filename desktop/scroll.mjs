import assert from "node:assert/strict";
import { setLayout } from "./responses.mjs";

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
  await cancelWrappedResize(page, { repo, put, agent });
}

async function cancelWrappedResize(page, { repo, put, agent }) {
  const path = "keep";
  put(
    path,
    Array.from({ length: 300 }, (_, i) => `${i} ${"word ".repeat(10 + (i % 12))}\n`).join(""),
  );
  const review = agent("submit", {
    repo,
    head: "WORKTREE",
    base: "HEAD",
    mode: "non_blocking",
    items: [{ path }],
  });
  put(path, "Keep\n");
  await page.goto(review.url);
  const code = page.locator(".code");
  await code.locator("#row-0").waitFor();
  await code.focus();
  await page.keyboard.press("s");
  await page.locator(".code.split #row-0").waitFor();
  await page.keyboard.press("y");
  await page.locator(".code.split.wrap #row-0").waitFor();
  await code.evaluate((el) => {
    el.scrollTop = 150 * parseFloat(getComputedStyle(el).lineHeight);
  });
  await code.hover({ position: { x: 80, y: 250 } });
  const first = await page.waitForFunction(() => {
    const el = document.querySelector(".code");
    const y = el.getBoundingClientRect().top;
    return [...el.querySelectorAll(".row")].find((r) => r.getBoundingClientRect().bottom > y + 1)
      ?.id;
  });
  const row = code.locator(`#${await first.jsonValue()}`);
  const top = async () => row.evaluate((el) => el.getBoundingClientRect().top);
  const before = await top();
  const edge = page.getByRole("separator", { name: "Side panel width" });
  const { x, y, width, height } = await edge.boundingBox();
  await page.mouse.move(x + width / 2, y + height / 2);
  await page.mouse.down();
  await page.mouse.move(x + 120, y + height / 2);
  await page.waitForFunction((x) => document.querySelector("aside").clientWidth > x + 100, x);
  await page.keyboard.press("Escape");
  await page.mouse.up();
  await page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
  );
  assert.ok(Math.abs((await top()) - before) <= 1, "cancel moved the wrapped row");
  await code.focus();
  await page.keyboard.press("y");
  await page.locator(".code:not(.wrap) .row").first().waitFor();
}

// Compare actual glyph positions, including both sides of a split and both
// gutters of a unified diff. Even subpixel errors accumulate down the page.
export async function stableWrap(page, { repo, base, head, agent }) {
  const code = page.locator(".code");
  const positions = () =>
    code.evaluate((el) => {
      const box = el.getBoundingClientRect();
      const range = document.createRange();
      const visible = [];
      for (const cell of el.querySelectorAll(".number, .source")) {
        if (!cell.textContent) continue;
        range.selectNodeContents(cell.querySelector(".ink") ?? cell);
        const rect = range.getBoundingClientRect();
        if (rect.bottom > box.top && rect.top < box.bottom)
          visible.push([cell.textContent, rect.top]);
      }
      return { scroll: el.scrollTop, visible };
    });

  for (const layout of ["snapshot", "unified", "split"]) {
    const review = agent("submit", {
      repo,
      head,
      base: layout === "snapshot" ? undefined : base,
      mode: "non_blocking",
      items: [{ path: "src/compare.txt" }],
    });
    await page.goto(review.url);
    await page.locator(".code:not(.wrap) #row-0").waitFor();
    if (layout === "split") {
      await page.keyboard.press("s");
      await page.locator(".code.split #row-0").waitFor();
      await page.evaluate(() => {
        document.documentElement.style.setProperty("zoom", "112.5%", "important");
      });
    }
    const line = await code.evaluate((el) => parseFloat(getComputedStyle(el).lineHeight));
    // Whole pixels, so only a zoom gives rows that start within one.
    assert.equal(Number.isInteger(line * (layout === "split" ? 1.125 : 1)), layout !== "split");
    const last = await code.evaluate((el) => Number(el.querySelector(".row").ariaSetSize) - 1);
    for (const row of [0, 55, last]) {
      await code.evaluate(
        (el, y) => {
          el.scrollTop = y;
        },
        row ? row * line + 7 : 0,
      );
      await code.locator(`#row-${row}`).waitFor();
      const before = await positions();
      assert.ok(before.visible.length > 20);
      for (const click of [true, false]) {
        for (const wrap of [true, false]) {
          // The menu has it where there are layouts to choose.
          if (click && layout === "snapshot")
            await page.getByRole("button", { name: "Wrap lines", exact: true }).click();
          else if (click) await setLayout(page, "Wrap lines");
          else await page.keyboard.press("y");
          await page.locator(`.code${wrap ? ".wrap" : ":not(.wrap)"} #row-${row}`).waitFor();
          assert.deepEqual(await positions(), before, `${layout} row ${row}, wrap ${wrap}`);
        }
      }
    }
  }
}

// Read the actual highlighted rows. The same line numbers span more rows
// in a unified comparison and more pixels when either side wraps.
export async function readingContext(page, repo, agent, window) {
  const original = window ? await window.evaluate((w) => w.getContentSize()) : page.viewportSize();
  const resize = (width, height) =>
    window
      ? window.evaluate((w, size) => w.setContentSize(...size), [width, height])
      : page.setViewportSize({ width, height });
  const path = "global_state.rs";
  const code = page.locator(".code");
  const press = (key) => page.keyboard.press(key);
  const click = async (id) => {
    const link = page.locator(`[data-item="${id}"] .itemLink`);
    if (!(await link.isVisible())) await page.getByLabel("Toggle left panel").click();
    await link.click();
  };
  async function check(row, last, side = "head") {
    await code.locator(`#row-${row}.active[data-active=${side}] .range`).waitFor();
    // The first page starts at the requested line. Wait for the context
    // above it before measuring, including on an uncached visit.
    if (row)
      await code
        .locator(`#row-${row - 1} .source`)
        .first()
        .waitFor();
    const box = await code.evaluate(
      async (el, [row, last]) => {
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        const first = el.querySelector(`#row-${row}`).getBoundingClientRect();
        const end = el.querySelector(`#row-${last}:has(.range)`)?.getBoundingClientRect();
        const scale = el.getBoundingClientRect().width / el.offsetWidth;
        return {
          y: (first.top - el.getBoundingClientRect().top) / scale,
          height: el.clientHeight,
          span: end && (end.bottom - first.top) / scale,
          line: parseFloat(getComputedStyle(el).lineHeight),
          scroll: el.scrollTop,
          remaining: el.scrollHeight - el.clientHeight - el.scrollTop,
        };
      },
      [row, last],
    );
    const detail = JSON.stringify({ row, last, ...box });
    if (last === undefined) assert.ok(Math.abs(box.y) < 2, detail);
    else if (!row) assert.equal(box.scroll, 0);
    else if (last === 999) assert.ok(Math.abs(box.remaining) < 2, detail);
    else {
      assert.ok(box.y > 0 && box.span > 0, detail);
      assert.ok(Math.abs(box.y + box.span / 2 - box.height / 3) < 2, detail);
    }
    return box;
  }
  const wrap = await code.evaluate((el) => el.classList.contains("wrap"));
  const setWrap = async (value) => {
    if ((await code.evaluate((el) => el.classList.contains("wrap"))) !== value) await press("y");
    await page.locator(value ? ".code.wrap" : ".code:not(.wrap)").waitFor();
  };
  const open = (base) =>
    agent("submit", {
      repo,
      head: "HEAD",
      base,
      mode: "non_blocking",
      title: "Read with context",
      items: [
        { id: "start", path, lines: [[1, 2]] },
        {
          id: "short",
          path,
          lines: [
            [592, 603],
            [850, 850],
          ],
          note: "Inspect the update.",
        },
        { id: "long", path, lines: [[180, 510]] },
        { id: "end", path, lines: [[998, 1000]] },
        { id: "wrapped", path, lines: [[341, 342]] },
        { id: "huge", path, lines: [[430, 430]] },
        { id: "across", path, lines: [[790, 791]] },
        { id: "opening", path: "opening.rs", [base ? "base_lines" : "lines"]: [[7, 8]] },
        ...(base ? [{ id: "old", path, base_lines: [[597, 600]] }] : []),
      ],
    });
  const snapshot = open();
  const comparison = open("earlier");
  try {
    await resize(1420, 910);
    await page.goto(snapshot.items[0].url);
    await check(0, 1);
    await setWrap(false);
    await click("short");
    await check(591, 602);
    await press("j");
    await check(179);
    await press("k");
    await check(591, 602);
    await click("end");
    await check(997, 999);
    await click("short");
    await check(591, 602);
    await press("Control+g");
    await page.getByLabel("Line number").fill("720");
    await press("Enter");
    await code.locator("#row-719.active").waitFor();
    const saved = await code.evaluate((el) => el.scrollTop);
    await page.locator('.file[data-path="global_state.rs"]').click();
    // The file is open at an entry, and goes back to it.
    await check(591, 602);
    await press("Alt+ArrowLeft");
    await code.locator("#row-719.active").waitFor();
    assert.equal(await code.evaluate((el) => el.scrollTop), saved);

    await resize(1210, 830);
    await setWrap(true);
    await click("opening");
    const opening = await check(6, 7);
    await click("short");
    await check(591, 602);
    await press("Alt+ArrowLeft");
    await code.locator("#row-6.active .range").waitFor();
    await code.locator("#row-5").waitFor();
    assert.equal((await check(6, 7)).scroll, opening.scroll);
    await press("Alt+ArrowRight");
    await check(591, 602);
    await click("opening");
    await check(6, 7);

    // Start with a fresh row cache each time. A reader can act before
    // the first six lines arrive, even without changing the scroll offset.
    for (const action of ["scroll", "ArrowDown", "Shift+ArrowDown"]) {
      const release = Promise.withResolvers();
      const route = "**/owner/file_rows";
      const hold = async (request) => {
        const input = request.request().postDataJSON();
        if (input.path === "opening.rs" && input.offset === 0) await release.promise;
        await request.continue();
      };
      await page.route(route, hold);
      try {
        await page.goto(snapshot.items.at(-1).url);
        await code.locator("#row-6.active .range").waitFor();
        assert.equal(await code.locator("#row-5").count(), 0);
        if (action === "scroll") await code.evaluate((el) => el.scrollBy(0, 45));
        else {
          await press(action);
          await code.locator("#row-7.active").waitFor();
        }
        const position = () =>
          code.locator("#row-6").evaluate((el) => el.getBoundingClientRect().top);
        const before = await position();
        release.resolve();
        await code.locator("#row-5").waitFor();
        assert.ok(Math.abs((await position()) - before) < 2, action);
      } finally {
        release.resolve();
        await page.unroute(route, hold);
      }
    }
    await setWrap(false);
    await resize(1420, 910);
    await page.goto(comparison.items[0].url);
    await check(0, 1);
    await click("short");
    await check(591, 606);
    // The second requested line is beyond the first page of display rows.
    await click("across");
    await check(793);
    await click("old");
    await check(596, 599, "base");
    await press("s");
    await page.locator(".code.split").waitFor();
    await resize(660, 690);
    await page.evaluate(() => {
      document.documentElement.style.setProperty("zoom", "125%", "important");
    });
    await setWrap(true);
    await click("wrapped");
    const wrapped = await check(340, 341);
    assert.ok(wrapped.span > 2.5 * wrapped.line);
    await click("huge");
    await check(429);
    await click("old");
    await check(596, 599, "base");
    await click("opening");
    await check(6, 7, "base");
  } finally {
    await page.evaluate(() => {
      document.documentElement.style.zoom = "";
    });
    await resize(...(window ? original : [original.width, original.height]));
    await setWrap(wrap);
    for (const { review_id } of [snapshot, comparison]) agent("withdraw", { review_id });
  }
}
