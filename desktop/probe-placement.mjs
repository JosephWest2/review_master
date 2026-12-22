// A probe of where the pop-up list goes, outside the regular suite because
// it takes a long time. `RVW_PLACEMENT_PROBE=1 make desktop-test` runs it in
// the desktop shell and in Chrome, there also with the CPU slowed, and fails
// with every placement that breaks the rule in docs/using.md:
// - the list covers neither its name nor where the reader last went;
// - at 700 × 500 and larger it stays inside the code pane;
// - it leaves the pane only upward, only where no band of the pane clear of
//   the name and the destination holds its controls and first result (at
//   most three lines of it), and by no more than those need.
import { horizontalLists, point } from "./navigation.mjs";

const sizes = [
  [360, 300],
  [420, 320],
  [500, 380],
  [520, 300],
  [520, 385],
  [600, 420],
  [700, 500],
  [900, 600],
  [980, 640],
  [1100, 800],
  [1280, 800],
  [1600, 1000],
];
// The file, the line and word the list opens from, and the key that opens it.
// The uses of compute lead through other files, and a jump adds a banner.
const lists = [
  ["locations.ts", "tally(6)", "tally", "w"],
  ["main.ts", "obj.pick", "pick", "g"],
  ["main.ts", "math.compute", "compute", "w"],
];

// Every placement after one step, checked in the page.
function inspect({ name, destination, strict }) {
  const panel = document.querySelector(".locations");
  if (!panel) return { skipped: true };
  const result = inspectPanel(panel, { name, destination, strict });
  const box = panel.getBoundingClientRect();
  const view = document.querySelector(".code")?.getBoundingClientRect();
  const span = (r) => (r ? `${Math.round(r.top)}–${Math.round(r.bottom)}` : "none");
  return { ...result, box: span(box), view: span(view) };

  function inspectPanel(panel, { name, destination, strict }) {
    const code = document.querySelector(".code");
    const box = panel.getBoundingClientRect();
    const hidden = getComputedStyle(panel).visibility === "hidden";
    if (!code?.clientHeight)
      return hidden || !panel.dataset.arrow ? {} : { failure: "arrow while the file has no size" };
    if (hidden) return { failure: "hidden over a file with a size" };
    const view = code.getBoundingClientRect();
    const top = view.top;
    const bottom = Math.min(view.top + code.clientHeight, innerHeight);
    const word = (source, text) => {
      const walker = document.createTreeWalker(source, NodeFilter.SHOW_TEXT);
      for (let t = walker.nextNode(); t; t = walker.nextNode()) {
        const at = t.data.indexOf(text);
        if (at < 0) continue;
        const range = document.createRange();
        range.setStart(t, at);
        range.setEnd(t, at + text.length);
        return range.getBoundingClientRect();
      }
    };
    const path = code.getAttribute("aria-label");
    let nameBox;
    if (path === name.path)
      for (const source of code.querySelectorAll("[data-side=head] .source"))
        if (source.textContent.includes(name.line)) {
          nameBox = word(source, name.word);
          break;
        }
    let goneTo;
    let lineGoneTo;
    if (destination && path === destination.path) {
      const source = code.querySelector(
        `.row[data-row="${destination.row}"] [data-side=${destination.side}] .source`,
      );
      // A cursor move goes to the line rather than a word.
      goneTo = source && (destination.word ? word(source, destination.word) : undefined);
      lineGoneTo = source?.getBoundingClientRect();
    }
    const shown = (r) => r?.height && r.bottom > top && r.top < bottom;
    const obstacles = [nameBox, goneTo ?? lineGoneTo].filter(shown);
    // Only the part of a name or destination inside the code view can be covered.
    const over = (r) =>
      Math.min(box.right, r.right) - Math.max(box.left, r.left) > 1 &&
      Math.min(box.bottom, r.bottom, bottom) - Math.max(box.top, r.top, top) > 1;
    if (shown(nameBox) && over(nameBox))
      return {
        failure: "covers its name",
      };
    if (shown(goneTo) && over(goneTo)) return { failure: "covers the destination" };
    if (!shown(nameBox) && panel.dataset.arrow) return { failure: "arrow with its name away" };
    const sides =
      box.left >= view.left - 1 &&
      box.right <= Math.min(view.left + code.clientWidth, innerWidth) + 1 &&
      box.bottom <= bottom + 1;
    if (!sides) return { failure: "outside the pane's sides or bottom" };
    if (box.top >= top - 1) return {};
    if (strict)
      return {
        failure: `above the pane by ${Math.round(top - box.top)} px`,
      };
    const list = panel.querySelector(".results");
    const max = panel.style.maxHeight;
    panel.style.maxHeight = "none";
    const row = list.querySelector("button");
    const start = list.getBoundingClientRect().top - list.scrollTop;
    const first = row
      ? Math.min(
          row.getBoundingClientRect().bottom - start,
          3 * parseFloat(getComputedStyle(row).lineHeight),
        )
      : 0;
    const need = panel.offsetHeight - list.clientHeight + first;
    panel.style.maxHeight = max;
    let band = 0;
    let from = top;
    for (const r of [...obstacles, { top: bottom + 4, bottom: bottom + 4 }].sort(
      (a, b) => a.top - b.top,
    )) {
      band = Math.max(band, Math.min(r.top - 4, bottom) - from);
      from = Math.max(from, r.bottom + 4);
    }
    if (box.top < 0) return { failure: "past the window's top" };
    if (band >= need + 2)
      return {
        failure: `above the pane with a ${Math.round(band)} px band free`,
      };
    // Positions snap to device pixels.
    if (box.top < top - need - 6.5)
      return {
        failure: `${Math.round(top - box.top)} px above the pane, need ${Math.round(need)}`,
      };
    return {};
  }
}

export async function placementProbe(page, review, window, phase, label, rates = [1]) {
  const press = (key) => page.keyboard.press(key);
  const file = page.locator(".code");
  const results = page.locator(".locations .results");
  const resize = (width, height) =>
    window
      ? window.evaluate((w, size) => w.setContentSize(...size), [width, height])
      : page.setViewportSize({ width, height });
  const frames = () =>
    page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const settled = async () => {
    await page
      .waitForFunction(() => document.querySelector(".code")?.clientHeight > 0, null, {
        timeout: 15_000,
      })
      .catch(() => {});
    // Bars above the code, such as Find and a banner, settle over a few
    // frames. Check the list once the code stays put.
    await page.evaluate(
      () =>
        new Promise((done) => {
          let last = "";
          let left = 60;
          const step = () => {
            const r = document.querySelector(".code")?.getBoundingClientRect();
            const now = r ? `${r.top} ${r.left} ${r.width} ${r.height}` : "";
            if (now === last || !--left) done();
            else {
              last = now;
              requestAnimationFrame(step);
            }
          };
          requestAnimationFrame(step);
        }),
    );
    await frames();
  };
  const cdp = window ? undefined : await page.context().newCDPSession(page);
  let count = 0;
  const failures = [];
  // Steps that could not be taken, such as a name that never showed.
  const setups = [];
  let context = "";
  let name;
  let destination;
  const check = async (step, strict) => {
    const result = await page.evaluate(inspect, { name, destination, strict });
    if (result.skipped) return;
    count++;
    if (result.failure)
      failures.push(
        `${context} ${step}: ${result.failure} (list ${result.box}, view ${result.view})`,
      );
  };
  // Where the cursor is now, as the place the reader went.
  const went = async (word) => {
    if (!(await file.evaluate((e) => e.clientHeight > 0).catch(() => false))) {
      destination = undefined;
      return;
    }
    const active = file.locator(".row.active").first();
    const row = await active.getAttribute("data-row").catch(() => null);
    const path = await file.getAttribute("aria-label").catch(() => null);
    destination = row === null ? undefined : { path, row, side: "head", word };
  };
  for (const rate of rates) {
    await cdp?.send("Emulation.setCPUThrottlingRate", { rate });
    // RVW_PLACEMENT_PROBE=900x600 limits the probe to one size.
    const only = process.env.RVW_PLACEMENT_PROBE?.includes("x") && process.env.RVW_PLACEMENT_PROBE;
    for (const [width, height] of sizes.filter(
      ([w, h]) => !only || only.split(",").includes(`${w}x${h}`),
    ))
      for (const split of [true, false])
        for (const [path, line, word, key] of lists) {
          context = `${label} ${rate}x ${width}x${height} ${split ? "split" : "single"} ${path} ${key}`;
          phase?.(`placement probe ${context}`);
          const strict = width >= 700 && height >= 500;
          try {
            name = { path, line, word };
            destination = undefined;
            await resize(width, height);
            await page.goto(review.items[0].url);
            await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
            if (path !== "main.ts") {
              await press("Control+p");
              await page.getByRole("textbox", { name: "Find a file" }).fill(path);
              await page.locator(".finder .option").filter({ hasText: path }).first().click();
              await page.locator(`.code[aria-label="${path}"] .source`).first().waitFor();
            }
            await file.focus();
            if ((await file.evaluate((e) => e.classList.contains("split"))) !== split)
              await press("s");
            await page.locator(split ? ".code.split" : ".code:not(.split)").waitFor();
            if (await file.evaluate((e) => e.classList.contains("wrap"))) await press("y");
            if (width === 900 && height === 600 && path === "locations.ts") {
              await page.locator(".code:not(.wrap) .source").first().waitFor();
              await horizontalLists(page, split).catch((error) => {
                failures.push(`${context} horizontal scroll: ${error.message}`);
              });
            }
            await file
              .locator("[data-side=head] .source")
              .filter({ hasText: line })
              .first()
              .evaluate((el) => el.scrollIntoView({ block: "center", inline: "center" }));
            await page.mouse.move(10, 10);
            await point(page, line, word);
            await press(key);
            await results.locator("button").first().waitFor();
            await frames();
            await check("opened", strict);
            for (let i = 0; i < 3; i++) {
              await press("F8");
              await frames();
              await went(word);
              await check(`F8 ${i + 1} at once`, strict);
              await settled();
              await went(word);
              await check(`F8 ${i + 1}`, strict);
            }
            // The pointer rests three lines from the destination, then the code scrolls.
            if (destination) {
              const rest = await file
                .locator(`.row[data-row="${Number(destination.row) + 3}"] [data-side=head] .source`)
                .boundingBox()
                .catch(() => null);
              if (rest) {
                await page.mouse.move(rest.x + 30, rest.y + rest.height / 2);
                for (const dy of [40, 40, -40]) {
                  await page.mouse.wheel(0, dy);
                  await frames();
                  await check(`pointer rests, wheel ${dy}`, strict);
                }
              }
              await page.mouse.move(10, 10);
            }
            await file.focus();
            await press("Control+f");
            await settled();
            await check("Find bar open", strict);
            await press("Escape");
            await settled();
            await check("Find bar closed", strict);
            await press("Control+f");
            await page.getByLabel("Search in the file", { exact: true }).fill(word);
            for (let i = 0; i < 3; i++) {
              await page.keyboard.press("Enter");
              await settled();
              // Find goes to its current match. The active row can follow the
              // pointer once the match leaves the view.
              const row = await page.evaluate(() => {
                const [range] = CSS.highlights.get("current-match") ?? [];
                const node = range?.startContainer;
                return (node?.parentElement ?? node)?.closest(".row")?.dataset.row;
              });
              const path = await file.getAttribute("aria-label");
              destination = row === undefined ? undefined : { path, row, side: "head", word };
              await check(`Find Enter ${i + 1}`, strict);
            }
            await press("Escape");
            await settled();
            await check("Find closed after Enter", strict);
            await resize(width - 80, height - 40);
            await settled();
            await check("smaller", false);
            await resize(width, height);
            await settled();
            await check("back", strict);
            await file.focus();
            for (const step of ["left panel", "left panel back"]) {
              await press("[");
              await settled();
              await check(step, strict);
            }
            await page.mouse.move(width / 2, height / 2);
            for (const dy of [120, -120]) {
              await page.mouse.wheel(0, dy);
              await frames();
              await check(`wheel ${dy}`, strict);
            }
            await file.focus();
            // A cursor move goes to no word in particular.
            for (const keys of ["PageDown", "PageUp"]) {
              await press(keys);
              await settled();
              await went(undefined);
              await check(keys, strict);
            }
            if (window) {
              const ratio = await page.evaluate(() => devicePixelRatio);
              for (const zoom of [1.25, 1]) {
                await window.evaluate((w, z) => w.webContents.setZoomFactor(z), zoom);
                // The zoom reaches the page some time after the call returns.
                await page.waitForFunction(
                  (r) => Math.abs(devicePixelRatio - r) < 0.01,
                  ratio * zoom,
                );
                await settled();
                await check(`zoom ${zoom}`, zoom === 1 && strict);
              }
            }
            await file.focus();
            await press("Escape");
          } catch (error) {
            setups.push(`${context}: ${error.message.split("\n")[0]}`);
          }
        }
  }
  await cdp?.send("Emulation.setCPUThrottlingRate", { rate: 1 });
  return { count, failures, setups };
}
