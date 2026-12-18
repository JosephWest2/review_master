import assert from "node:assert/strict";
import { changeDelay, point } from "./navigation.mjs";

export async function scrollPeek(page, review, window) {
  const lookup = review.items.findIndex((item) => item.path === "lookup.py");
  assert.ok(lookup > 0);
  const original = window ? await window.evaluate((w) => w.getSize()) : page.viewportSize();
  const resize = (width, height) =>
    window
      ? window.evaluate((w, size) => w.setSize(...size), [width, height])
      : page.setViewportSize({ width, height });
  const press = (key) => page.keyboard.press(key);
  const main = page.locator('.readingSurface > .canvas > .code[aria-label="lookup.py"]');
  const pane = page.locator(".peek");
  const source = pane.locator(".code");
  const card = page.locator(".signature");
  const active = (line) => source.locator(`.row.active[data-row="${line - 1}"]`).waitFor();
  const marked = source.locator(".range .source").filter({ hasText: "def subtotal" });
  const requests = [];
  const listen = (r) => {
    if (/\/assets\/|\/owner\/(file_rows|file_tree|navigation|get_setting)$/.test(r.url()))
      requests.push(new URL(r.url()).pathname);
  };
  try {
    await resize(1440, 900);
    await page.goto(review.items[lookup].url);
    await main.locator(".source").filter({ hasText: "cost =" }).first().waitFor();
    const url = page.url();
    for (const side of ["head", "base"]) {
      if (side === "base") {
        await press("s");
        await page.locator(".code.split").waitFor();
        await resize(480, 580);
        await page.locator("aside").waitFor({ state: "hidden" });
      }
      if (side === "head") {
        await main.locator("#row-87").waitFor();
        await main.evaluate((el) => {
          el.scrollLeft = 40;
        });
      }
      const left = () => main.evaluate((el) => el.scrollLeft);
      const horizontal = await left();
      if (side === "head") assert.equal(horizontal, 40);
      const other = side === "base" ? "head" : "base";
      const name = (line, name = "rate") =>
        point(page, line, name, side, page.locator(".peek .code"));
      const docs = card.locator(".documentation").filter({ hasText: `The ${side} rate.` });
      await point(page, "cost =", "subtotal", side);
      const top = () => main.evaluate((node) => node.scrollTop);
      const origin = await top();
      assert.ok(origin > 0);
      await press("v");
      await pane.filter({ hasText: "def subtotal" }).waitFor();
      if (side === "head") {
        // Leave and return to the same pixel after closing a docked Peek.
        await press("Escape");
        await pane.waitFor({ state: "detached" });
        await page.mouse.move(10, 10);
        await point(page, "cost =", "subtotal", side);
        await card.filter({ hasText: "subtotal" }).waitFor();
        await press("v");
        await marked.waitFor();
      }
      const opening = await pane.evaluate((node) => {
        const code = node.querySelector('[role="listbox"]');
        return code?.scrollTop > 0 && code.scrollHeight > code.clientHeight * 100;
      });
      assert.ok(opening, "Peek must scroll above the definition and through the rest of the file");
      await marked.waitFor();
      assert.equal(await left(), horizontal);
      assert.equal(await source.evaluate((node) => document.activeElement === node), true);
      assert.equal(await source.locator(`[data-side=${other}]`).count(), 0);
      assert.match(await source.textContent(), new RegExp(`# ${side} only`));
      assert.doesNotMatch(await source.textContent(), new RegExp(`# ${other} only`));
      assert.equal(await marked.locator(".t-keyword").first().textContent(), "def");
      // Rows paint before the streamed name table. Wait for the definition
      // underline before moving among names with the keyboard.
      await page.waitForFunction(
        () => CSS.highlights.get("peek-follow")?.values().next().value?.toString() === "subtotal",
      );
      await press("ArrowDown");
      await active(10002);
      await press("ArrowRight");
      await docs.waitFor();
      await press("Shift+ArrowDown");
      assert.equal(await card.count(), 0);
      await page.waitForFunction(() => CSS.highlights.get("peek-selection")?.size === 2);
      await press("Home");
      await active(1);
      await press("PageDown");
      await source.locator(".row.active:not([data-row='0'])").waitFor();
      await press("End");
      await active(20000);
      await name("last =");
      await docs.waitFor();
      assert.ok(
        await source.evaluate(
          (node) =>
            node.querySelectorAll(".row").length <
            node.clientHeight / parseFloat(getComputedStyle(node).lineHeight) + 24,
        ),
      );
      assert.equal(await top(), origin);
      // Wheel across page boundaries in both directions, with the pointer
      // over the actual nested scroller. Row numbers here are source lines.
      async function wheel(line, text) {
        const delta = await source.evaluate((node, line) => {
          const height = parseFloat(getComputedStyle(node).lineHeight);
          return (line - 3) * height - node.scrollTop;
        }, line);
        await source.hover({ position: { x: 12, y: 12 } });
        await page.mouse.wheel(0, delta);
        await source
          .locator(`[data-row="${line - 1}"] .source`)
          .filter({ hasText: text })
          .waitFor();
        await name(text);
        await docs.waitFor();
        assert.equal(await top(), origin);
      }
      await wheel(9001, "early =");
      await wheel(11001, "late =");
      await wheel(10002, "return rate");
      await marked.waitFor();
      const delay = async (ms) => {
        await changeDelay(page, ms);
        await page
          .locator(".messages > div")
          .filter({ hasText: "viewer.signature_delay_ms" })
          .getByRole("button", { name: "Dismiss" })
          .click();
      };
      // Leave the shared setting untouched while the paired browser is idle.
      if (!window) await delay(400);
      const started = await page.evaluate(() => performance.now());
      await name("return rate", "len");
      if (!window) assert.equal(await card.count(), 0);
      await card.filter({ hasText: "len(obj, /)" }).waitFor();
      if (!window) {
        assert.ok((await page.evaluate(() => performance.now())) - started >= 400);
        await delay(0);
      }
      page.on("request", listen);
      const position = await name("return rate");
      await docs.waitFor();
      assert.ok(
        await card.evaluate((node) => {
          const box = node.getBoundingClientRect();
          const mark = CSS.highlights
            .get("peek-follow")
            .values()
            .next()
            .value.getBoundingClientRect();
          const peek = document.querySelector(".peek");
          const header = peek.querySelector(".locationHeader").getBoundingClientRect();
          const pane = peek.getBoundingClientRect();
          const inside = box.top >= header.bottom && box.bottom <= pane.bottom;
          return (
            box.left >= 0 &&
            box.top >= 0 &&
            box.right <= innerWidth &&
            box.bottom <= innerHeight &&
            node.scrollHeight <= node.clientHeight + 1 &&
            (box.left > mark.right || box.bottom < mark.top || box.top > mark.bottom) &&
            (box.bottom <= pane.top || inside)
          );
        }),
      );
      await name("return rate", "len");
      await name("return rate");
      assert.deepEqual(requests, [], "pointing uses the existing links");
      for (const key of ["v", "g", "w", "c"]) await press(key);
      const mod = process.platform === "darwin" ? "Meta" : "Control";
      await page.keyboard.down(mod);
      await page.mouse.click(...position);
      await page.keyboard.up(mod);
      assert.equal(await pane.count(), 1);
      assert.equal(await page.locator(".locations, .blurb, dialog[open]").count(), 0);
      assert.deepEqual(requests, [], "commands in Peek must not follow the old source target");
      page.off("request", listen);
      await page.mouse.dblclick(...position);
      assert.equal(await card.count(), 0);
      assert.equal(
        await page.evaluate(() =>
          CSS.highlights.get("peek-selection").values().next().value.toString(),
        ),
        "rate",
      );
      // Intercept clipboard items without replacing the system clipboard.
      async function copy() {
        await page.evaluate(() => {
          navigator.clipboard.write = async ([item]) => {
            delete navigator.clipboard.write;
            window.peekCopy = await (await item.getType("text/plain")).text();
          };
        });
        await press(`${mod}+c`);
        await page.waitForFunction(() => window.peekCopy !== undefined, null, { timeout: 15000 });
        return page.evaluate(() => {
          const text = window.peekCopy;
          delete window.peekCopy;
          return text;
        });
      }
      assert.equal(await copy(), "rate");
      await press(`${mod}+a`);
      const lines = (await copy()).split("\n");
      assert.equal(lines.length, 20001);
      assert.equal(lines[0], "def rate(count):");
      assert.equal(lines[10501], `# ${side} only`);
      assert.equal(lines[19999], "last = rate(3)");
      assert.ok(!lines.includes(`# ${other} only`));
      // The reader should have discarded distant pages even though copy
      // just walked the whole file. Home reads the first page again.
      page.on("request", listen);
      await press("Home");
      await active(1);
      page.off("request", listen);
      assert.ok(requests.includes("/owner/file_rows"), "release distant Peek rows after copy");
      requests.length = 0;
      await press("Escape");
      await pane.waitFor({ state: "detached" });
      assert.equal(await main.evaluate((node) => document.activeElement === node), true);
      assert.equal(await top(), origin);
      assert.equal(page.url(), url);
      assert.equal(await left(), horizontal);
      await point(page, "cost =", "subtotal", side);
      await press("v");
      await marked.waitFor();
      await press("End");
      await active(20000);
      await pane.getByRole("button", { name: "Open definition" }).click();
      await page
        .locator(`.code[aria-label="prices.py"] .row.active[data-active=${side}]`)
        .filter({ hasText: "def subtotal" })
        .waitFor();
      assert.equal(await pane.count(), 0);
      await press("Alt+ArrowLeft");
      await main
        .locator(`.row.active[data-active=${side}]`)
        .filter({ hasText: "cost =" })
        .waitFor();
      assert.equal(await top(), origin);
      assert.equal(await left(), horizontal, "restore horizontal scroll on Back");
      assert.equal(
        await main.evaluate((node) => node.classList.contains("split")),
        side === "base",
      );
    }
    await placement(page, main, pane, resize);
    await cancellation(page, pane, main, review.items[lookup - 1].path);

    await resize(1440, 900);
    await page.goto(review.items[lookup].url);
    await main.locator(".source").filter({ hasText: "cost =" }).first().waitFor();
    // Opening Find over a scrolled Peek must keep typing in the query.
    // In Changes only, Find first switches the main pane to whole source.
    const query = page.getByLabel("Search in the file", { exact: true });
    const checks = [];
    const record = (request) => {
      if (request.url().endsWith("/owner/check_item")) checks.push(request);
    };
    page.on("request", record);
    try {
      // A split change can still be remounting Peek when Find takes focus.
      await point(page, "cost =", "subtotal", "head", main);
      await press("v");
      await marked.waitFor();
      const split = await main.evaluate((el) => el.classList.contains("split"));
      await press("s");
      await press("Control+f");
      await page.keyboard.type("a");
      await page.waitForFunction((wasSplit) => {
        const el = document.querySelector(".readingSurface > .canvas > .code");
        return el && el.classList.contains("split") !== wasSplit;
      }, split);
      await marked.waitFor();
      await page.keyboard.type("x");
      assert.equal(await query.inputValue(), "ax");
      assert.equal(checks.length, 0);
      await press("Escape");

      // A native dialog restores the previously focused element. The
      // pointer can still belong to Peek even if main had keyboard focus.
      await point(page, "cost =", "subtotal", "head", main);
      await page.mouse.down();
      await page.mouse.up();
      await point(page, "return rate", "rate", "head", source);
      await press("Control+g");
      const goto = page.getByRole("dialog", { name: "Go to line" });
      await goto.waitFor();
      await press("Escape");
      await goto.waitFor({ state: "detached" });
      await press("c");
      await press("g");
      assert.equal(await page.locator(".locations, .blurb, dialog[open]").count(), 0);
      assert.equal(await pane.count(), 1);

      // Moving over Peek while writing a comment changes which reader
      // should receive keyboard commands when the editor closes.
      await point(page, "cost =", "subtotal", "head", main);
      await page.mouse.down();
      await page.mouse.up();
      await press("c");
      const comment = page.locator(".blurb textarea");
      await comment.waitFor();
      await point(page, "return rate", "rate", "head", source);
      await press("Escape");
      await comment.waitFor({ state: "hidden" });
      assert.ok(await source.evaluate((el) => el === document.activeElement));
      await press("c");
      await press("g");
      assert.equal(await page.locator(".locations, .blurb, dialog[open]").count(), 0);
      assert.equal(await pane.count(), 1);

      // Escape in Find returns commands to the reader under the mouse.
      await point(page, "return rate", "rate", "head", source);
      await press("Control+f");
      await query.waitFor();
      await press("Escape");
      await query.waitFor({ state: "hidden" });
      assert.ok(await source.evaluate((el) => el === document.activeElement));
      await press("c");
      await press("g");
      assert.equal(await page.locator(".locations, .blurb, dialog[open]").count(), 0);
      assert.equal(await pane.count(), 1);
      await press("Escape");
      await pane.waitFor({ state: "detached" });
      await press("s");
      await main.locator(".source").filter({ hasText: "cost =" }).first().waitFor();

      for (const changes of [false, true]) {
        if (changes) {
          await main.focus();
          await press("z");
          await page.getByRole("button", { name: "Whole file", exact: true }).waitFor();
        }
        await point(page, "cost =", "subtotal", "head", main);
        await press("v");
        await marked.waitFor();
        // Keep the last page in flight while Find rebuilds Changes only.
        const held = changes ? await holdPeekRows(page, false) : undefined;
        try {
          const requested =
            changes &&
            page.waitForRequest((request) => {
              if (!request.url().endsWith("/owner/file_rows")) return false;
              const body = request.postDataJSON();
              return body.source_side && body.offset > 15000;
            });
          await press("End");
          if (changes) await requested;
          else await active(20000);
          await press("Control+f");
          await query.waitFor();
          await main.locator(".source").filter({ hasText: "cost =" }).first().waitFor();
        } finally {
          if (held) {
            await held.evaluate((resume) => resume());
            await held.dispose();
          }
        }
        await active(20000);
        await page.keyboard.type("x");
        assert.equal(await query.inputValue(), "x");
        assert.equal(checks.length, 0);
        // The toolbar can reduce the height. The last row stays visible
        // at the bottom, even if the scroll offset has to change.
        await page.waitForFunction(() => {
          const file = document.querySelector(".peek .code");
          return file && file.scrollHeight - file.scrollTop - file.clientHeight <= 1;
        });
        await press("Escape");
        await query.waitFor({ state: "hidden" });
        await press("Escape");
        await pane.waitFor({ state: "detached" });
      }
    } finally {
      page.off("request", record);
    }
    await coveredTarget(page, main, pane, resize);
    await pendingComparison(page, main, pane);

    // Peek in the current file must not take over its search or row IDs.
    await page.goto(review.items[0].url);
    const file = page.locator('.readingSurface > .canvas > .code[aria-label="main.ts"]');
    await file.locator(".row").first().waitFor();
    await press("Control+f");
    const find = page.getByLabel("Search in the file");
    await find.fill("twice");
    await page.waitForFunction(() => CSS.highlights.get("found")?.size === 2);
    await file.focus();
    await point(page, "twice(local)", "twice");
    await press("v");
    await pane.locator(".range").waitFor();
    const ids = await page.locator(".code .row").evaluateAll((nodes) => nodes.map((n) => n.id));
    assert.equal(new Set(ids).size, ids.length);
    await press("Escape");
    await pane.waitFor({ state: "detached" });
    assert.ok(await find.isVisible());
    assert.equal(await page.evaluate(() => CSS.highlights.get("found")?.size), 2);
    await press("Escape");
    await longLine(page, resize);
  } finally {
    page.off("request", listen);
    await resize(...(window ? original : [original.width, original.height]));
  }
}

async function coveredTarget(page, main, pane, resize) {
  // Move Peek under the stationary mouse by narrowing the reader. Focus
  // and the last real pointer event still belong to the main source.
  await resize(1440, 900);
  const call = main.locator('[data-side="head"] .source').filter({ hasText: "cost =" });
  await call.evaluate((el) => {
    const file = el.closest(".code");
    file.scrollTop +=
      el.getBoundingClientRect().top - file.getBoundingClientRect().top - file.clientHeight * 0.76;
  });
  await point(page, "cost =", "subtotal");
  await page.keyboard.press("v");
  await page.locator(".peek.docked .range").waitFor();
  await page.mouse.move(16, 16);
  const [x, y] = await point(page, "cost =", "subtotal");
  await resize(820, 900);
  await page.locator(".peek:not(.docked)").waitFor();
  assert.ok(
    await pane.evaluate((el, [x, y]) => el.contains(document.elementFromPoint(x, y)), [x, y]),
    "the same pointer must now be over Peek",
  );
  for (const key of ["g", "c"]) {
    await page.keyboard.press(key);
    assert.equal(await page.locator(".blurb").count(), 0, "a covered row cannot receive a comment");
    assert.equal(await pane.count(), 1, "a covered name cannot open its definition");
    assert.equal(await main.count(), 1);
  }
  await page.keyboard.press("Escape");
  await pane.waitFor({ state: "detached" });
}

// A second Peek may open after navigation begins but before its snapshot arrives.
async function pendingComparison(page, main, pane) {
  await main.evaluate((file) => {
    file.scrollTop = 88 * parseFloat(getComputedStyle(file).lineHeight);
  });
  await point(page, "cost =", "subtotal", "base");
  const held = await page.evaluateHandle(() => {
    const original = window.fetch;
    const gate = Promise.withResolvers();
    window.fetch = async (path, init) => {
      const reply = await original(path, init);
      if (path === "/owner/get_review") await gate.promise;
      return reply;
    };
    return () => {
      window.fetch = original;
      gate.resolve();
    };
  });
  const pending = page.waitForRequest("**/owner/get_review");
  try {
    await page.keyboard.press("d");
    await pending;
    await point(page, "cost =", "subtotal", "base");
    await page.keyboard.press("v");
    await pane.locator('.range[data-side="base"]').waitFor();
  } finally {
    await held.evaluate((resume) => resume());
    await held.dispose();
  }
  await page.getByRole("button", { name: "Compare with" }).filter({ hasText: "None" }).waitFor();
  await main.locator(".row.active").waitFor();
  assert.equal(await pane.count(), 0, "the previous comparison must not keep its Peek");
}

// The marked row can already be in view while the name itself is hidden.
async function longLine(page, resize) {
  const press = (key) => page.keyboard.press(key);
  await resize(520, 480);
  await press("Control+p");
  await page.getByRole("textbox", { name: "Find a file" }).fill("long-line.ts");
  await page.locator(".finder .option").filter({ hasText: "long-line.ts" }).first().click();
  const main = page.locator('.canvas > .code[aria-label="long-line.ts"]');
  await main.locator(".source").first().waitFor();
  for (const wrap of [false, true]) {
    await main.focus();
    if ((await main.evaluate((e) => e.classList.contains("wrap"))) !== wrap) await press("y");
    await page.locator(wrap ? ".canvas > .code.wrap" : ".canvas > .code:not(.wrap)").waitFor();
    await point(page, "displayTitle();", "displayTitle");
    await press("v");
    const pane = page.locator(".peek .code");
    const shown = () =>
      page.waitForFunction(() => {
        const code = document.querySelector(".peek .code");
        const name = CSS.highlights.get("peek-follow")?.values().next().value;
        if (!code || name?.toString() !== "displayTitle" || !code.contains(name.startContainer))
          return false;
        const box = code.getBoundingClientRect();
        const r = name.getBoundingClientRect();
        return (
          r.width > 0 &&
          r.left >= box.left &&
          r.right <= box.right &&
          r.top >= box.top &&
          r.bottom <= box.bottom
        );
      });
    await shown();
    await resize(360, 400);
    await page.waitForFunction(() => innerWidth <= 400);
    await shown();
    // Scrolling back deliberately takes precedence on the next resize.
    await pane.evaluate((el) => el.scrollTo(0, 0));
    await resize(520, 480);
    await page.waitForFunction(() => innerWidth > 450);
    await page.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
    );
    assert.deepEqual(await pane.evaluate((el) => [el.scrollLeft, el.scrollTop]), [0, 0]);
    await press("Escape");
    await page.locator(".peek").waitFor({ state: "detached" });
  }
  await press("y");
}

// Read the active source line in screen pixels, including reflow of a long
// comment above it. A bottom overlay must leave the whole viewport intact.
async function placement(page, main, pane, resize) {
  const press = (key) => page.keyboard.press(key);
  const settle = () =>
    page.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
    );
  const measure = async () => {
    await settle();
    return main.evaluate((node) => ({
      top: node.scrollTop,
      left: node.scrollLeft,
      width: node.clientWidth,
      height: node.clientHeight,
      context: node.querySelector("#row-87")?.offsetHeight,
      y: node.querySelector(".row.active").getBoundingClientRect().top,
    }));
  };
  const show = async (name, side, y) => {
    await settle();
    const line = main.locator(`[data-side=${side}] .source`).filter({ hasText: name });
    await line.evaluate((el, y) => {
      const code = el.closest(".code");
      code.scrollTop += el.getBoundingClientRect().top - code.getBoundingClientRect().top - y;
    }, y);
    await settle();
    await point(page, name, "subtotal", side);
    const before = await measure();
    await press("v");
    await pane.locator(`.range[data-side=${side}]`).waitFor();
    return before;
  };
  const close = async () => {
    await press("Escape");
    await pane.waitFor({ state: "detached" });
    return measure();
  };
  await press("y");
  await page.locator(".code.wrap.split #row-87").waitFor();
  const narrow = await show("cost =", "base", 125);
  assert.deepEqual(await measure(), narrow);
  assert.ok(
    await pane.evaluate((p) => {
      const box = p.getBoundingClientRect();
      const area = p.parentElement.getBoundingClientRect();
      return (
        box.bottom === area.bottom &&
        box.width === area.width &&
        box.height < area.height &&
        p.querySelector("small").clientWidth > 0
      );
    }),
  );
  assert.deepEqual(await close(), narrow);

  // A desktop can constrain the requested window size. Free the tree's
  // width on those displays so both clients exercise real wrapped reflow.
  const wide = async () => {
    await resize(1440, 820);
    await settle();
    if (await main.evaluate((node) => node.parentElement.clientWidth < 900)) {
      await press("[");
      await page.locator("aside").waitFor({ state: "hidden" });
    }
  };
  await wide();
  await press("s");
  await page.locator(".code.wrap:not(.split) #row-87").waitFor();
  const before = await show("cost =", "base", 230);
  const docked = await measure();
  assert.ok(docked.width < before.width && docked.context > before.context);
  const halves = await pane.evaluate((p) => {
    const area = p.parentElement;
    const reader = area.querySelector(":scope > .code");
    const strip = area.querySelector(":scope > .marks");
    return [
      reader.getBoundingClientRect().width + strip.getBoundingClientRect().width,
      p.getBoundingClientRect().width,
      area.clientWidth,
    ];
  });
  assert.ok(Math.abs(halves[0] - halves[1]) <= 1, JSON.stringify(halves));
  assert.ok(Math.abs(halves[0] + halves[1] - halves[2]) <= 1);
  assert.ok(Math.abs(docked.y - before.y) <= 1);
  // Zoom or a layout switch can change which placement fits. A loaded
  // definition stays on its original side even if the main layout changes.
  await press("End");
  const last = pane.locator('[data-side="base"] .source').filter({ hasText: "last =" });
  await last.waitFor();
  await resize(320, 580);
  await page.locator(".peek:not(.docked)").waitFor();
  await last.waitFor();
  await resize(960, 820);
  await settle();
  assert.equal(
    await main.locator(".row.active[data-active=base]").filter({ hasText: "cost =" }).count(),
    1,
    "expanding a window under the pointer should not move the target",
  );
  await press("s");
  await page.locator(".readingSurface > .canvas > .code.wrap.split #row-87").waitFor();
  await last.waitFor();
  await press("y");
  await page.locator(".readingSurface > .canvas > .code.split:not(.wrap) #row-87").waitFor();
  await pane.locator(".code:not(.wrap) .row.active[data-active=base][data-row='19999']").waitFor();
  await press("s");
  await page.locator(".readingSurface > .canvas > .code:not(.split) #row-87").waitFor();
  await press("y");
  await page.locator(".readingSurface > .canvas > .code.wrap #row-87").waitFor();
  await wide();
  await page.locator(".peek.docked").waitFor();
  await last.waitFor();
  const after = await close();
  assert.equal(after.width, before.width);
  assert.ok(Math.abs(after.y - before.y) <= 1);

  await press("End");
  const end = await show("final =", "head", 180);
  assert.deepEqual(await measure(), end, "avoid clamping a wrapped reader near the end");
  assert.deepEqual(await close(), end);
  await press("Home");
  await main.locator("#row-0").waitFor();
  await press("y");
}

// Hold a real reply until the view is gone. Check cancellation itself as
// well as the visible result after the late response has been released.
function holdPeekRows(page, first) {
  return page.evaluateHandle((first) => {
    const original = window.fetch;
    const gate = Promise.withResolvers();
    let pending;
    window.fetch = async (path, init) => {
      if (path === "/owner/file_rows") {
        const body = JSON.parse(init.body);
        if (body.source_side && (first ? body.navigation : body.offset > 15000)) {
          window.fetch = original;
          pending = init.signal;
          const response = await original(path, init);
          await gate.promise;
          return response;
        }
      }
      return original(path, init);
    };
    return () => {
      window.fetch = original;
      gate.resolve();
      return pending?.aborted;
    };
  }, first);
}

async function cancellation(page, pane, main, previous) {
  await page.locator(".readingSurface > .canvas > .code:not(.wrap) #row-0").waitFor();
  await main.evaluate((node) => {
    node.scrollTop = parseFloat(getComputedStyle(node).lineHeight) * 88;
  });
  const press = (key) => page.keyboard.press(key);
  const start = () => point(page, "cost =", "subtotal");
  for (const [action, leave] of [
    ["v", "Escape"],
    ["End", "d"],
    ["End", "k"],
  ]) {
    await start();
    if (action === "End") {
      await press("v");
      await pane.locator(".range").waitFor();
    }
    const held = await holdPeekRows(page, action === "v");
    let cancelled;
    try {
      const requested = page.waitForRequest((r) => {
        if (!r.url().endsWith("/owner/file_rows")) return false;
        const body = r.postDataJSON();
        return body.source_side && (action === "v" ? body.navigation : body.offset > 15000);
      });
      await press(action);
      await requested;
      await press(leave);
    } finally {
      cancelled = await held.evaluate((resume) => resume());
      await held.dispose();
    }
    assert.equal(cancelled, true);
    if (leave === "d") {
      await page
        .getByRole("button", { name: "Compare with" })
        .filter({ hasText: "None" })
        .waitFor();
      await main.locator(".row.active").waitFor();
    }
    if (leave === "k")
      await page.locator(`.code[aria-label="${previous}"] .source`).first().waitFor();
    assert.equal(await pane.count(), 0);
    assert.equal(await page.locator(".peek .signature, .followMessage").count(), 0);
  }
}
