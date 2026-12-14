import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export function codeFixture(root, env, rvw) {
  const repo = join(root, "follow");
  mkdirSync(repo);
  const options = { cwd: repo, env, encoding: "utf8" };
  const git = (...args) =>
    execFileSync(
      "git",
      ["-c", "user.name=Example", "-c", "user.email=test@example.invalid", ...args],
      options,
    );
  git("init", "-q", "-b", "main");
  const file = (path, body) => writeFileSync(join(repo, path), body);
  file("extra.ts", "export function find() {}\nexport function only() {}\n");
  file("more.ts", "export function find() {}\n");
  file("uses.ts", `import { compute } from './lib';\n${"compute(1);\n".repeat(67)}`);
  file(
    "range.ts",
    [
      `function tax() { return 2; }${"\n".repeat(198)}// ${"previous ".repeat(80)}`,
      "/** Computes the fee. */",
      `function fee() { tax(); } // ${"details ".repeat(80)}`,
      "\n".repeat(100),
    ].join("\n"),
  );
  const late = Array(301).fill("");
  late[0] = "/** Computes the fee. */";
  late[1] = "function fee() { return 2; }";
  late[187] = `// ${"details ".repeat(80)}`;
  late[199] = "const total = subtotal + tax + delivery - coupon - rebate;";
  late[200] = "const due = total + fee();";
  file("late.ts", late.join("\n"));
  file(
    "scroll.ts",
    [
      `// ${"details ".repeat(16)}`,
      "const due = price();",
      "function price() { return 7; }",
      "\n".repeat(43),
    ].join("\n"),
  );
  file("lib.rs", "pub mod fmt { pub use foreign::Extension as Write; }\n");
  file(
    "included.rs",
    "fn width_of_text(description: &str) -> usize {\n    description.chars().count()\n}\n",
  );
  file(
    "receipt.rs",
    `use core::fmt::Write;
fn width(description: String) -> usize {
    description.chars().count()
}
fn main() { println!("{}", width("ab".into())); }
`,
  );
  for (const n of [1, 2]) {
    file(
      "main.rs",
      `#! [allow(dead_code)]${n === 1 ? "" : " use foreign::Ticket as str;"}\ninclude!("included.rs");\n`,
    );
    file(
      "Cargo.toml",
      `[package]
name = "shop"
edition = "2024"
[lib]
name = "${n === 1 ? "shop" : "core"}"
path = "lib.rs"
[[bin]]
name = "receipt"
path = "receipt.rs"
[dependencies]
foreign = "1"
`,
    );
    file(
      "labels.rs",
      [
        "fn length(label: &str) -> usize {",
        n === 1 ? "    label.chars().count()" : "    label\n        .chars()\n        .count()",
        "}",
        "fn custom(data: Other) {",
        "    data.chars().count();",
        "}",
        "",
      ].join("\n"),
    );
    file(
      "sales.py",
      [
        "import statistics as stats",
        `from statistics import ${n === 1 ? "mean" : "median"} as middle`,
        "",
        "def invoice(prices):",
        `    total = sum(prices, start=${n})`,
        "    count = len(prices)",
        "    average = stats.mean(prices)",
        "    center = middle(prices)",
        "    return sorted(prices)",
        "",
        "def apply(sum, prices):",
        "    return sum(prices)",
        "",
      ].join("\n"),
    );
    file(
      "lib.ts",
      `${"\n".repeat(n - 1)}/** Adds ${n} to <value> 🍐 */\nexport function compute(value: number) {\n  return value + ${n};\n}\n`,
    );
    file(
      "main.ts",
      [
        "import * as math from './lib';",
        "import { remote } from 'external';",
        "function run(input: number, obj: any) {",
        "  const local = input;",
        `  /* 🍐 */ math.compute(local + ${n});`,
        "  obj.find();",
        "  obj.only();",
        "remote();",
        "/** Doubles the argument. */",
        "function twice(x: number) { return x * 2; }",
        "twice(local);",
        "}",
        "",
      ].join("\n"),
    );
    git("add", ".");
    git("commit", "-qm", "Change calculation");
    if (n === 1) git("branch", "earlier");
  }
  const submission = {
    repo,
    title: "Follow code",
    mode: "non_blocking",
    head: "HEAD",
    base: "earlier",
    items: [
      { path: "main.ts" },
      { path: "more.ts" },
      { path: "range.ts", lines: [[201, 201]] },
      { path: "late.ts", lines: [[201, 201]] },
      { path: "scroll.ts" },
      { path: "sales.py" },
      { path: "labels.rs" },
      { path: "receipt.rs" },
      { path: "included.rs" },
    ],
  };
  const review = JSON.parse(
    execFileSync(rvw, ["submit", "--json", "--input", "-"], {
      ...options,
      env: { ...env, RVW_SESSION: "sample" },
      input: JSON.stringify(submission),
    }),
  );
  function withdraw() {
    execFileSync(rvw, ["withdraw", "--json", "--input", "-"], {
      ...options,
      env: { ...env, RVW_SESSION: "sample" },
      input: JSON.stringify({ review_id: review.review_id }),
    });
  }
  return { repo, review, withdraw };
}

async function moveToName(page, line, name, side) {
  const source = page
    .locator(`.code [data-side=${side}] .source`)
    .filter({ hasText: line })
    .first();
  const [x, y] = await source.evaluate((node, name) => {
    const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    for (let text = walker.nextNode(); text; text = walker.nextNode()) {
      const i = text.data.indexOf(name);
      if (i < 0) continue;
      const range = document.createRange();
      range.setStart(text, i);
      range.setEnd(text, i + name.length);
      const box = range.getBoundingClientRect();
      return [box.left + box.width / 2, box.top + box.height / 2];
    }
    throw Error("No such name in source");
  }, name);
  await page.mouse.move(x, y);
  return [x, y];
}

export async function point(page, line, name, side = "head") {
  const position = await moveToName(page, line, name, side);
  await page.waitForFunction(
    ({ name, side }) => {
      const range = CSS.highlights.get("follow")?.values().next().value;
      return (
        range?.toString() === name &&
        range.startContainer.parentElement.closest(".cell").dataset.side === side
      );
    },
    { name, side },
  );
  return position;
}

const delayKey = "viewer.signature_delay_ms";
const delayRequest = (r) =>
  r.url().endsWith("/owner/get_setting") && r.postDataJSON().setting === delayKey;

async function changeDelay(page, value) {
  const loaded = page.waitForResponse((r) => delayRequest(r.request()));
  await page.evaluate(
    async ({ key, value }) => {
      const { owner } = await import("/session.js");
      const response = await owner("change_settings", { changes: [{ key, value }] });
      if (!response.ok) throw Error("Cannot change documentation delay");
    },
    { key: delayKey, value },
  );
  assert.equal((await (await loaded).json()).settings[0].value, value);
}

// Hold the actual startup response while the code and its links load.
export async function startupDocumentation(page, review) {
  const path = "**/owner/get_setting";
  const card = page.locator(".signature");
  const held = async (value, check) => {
    const ready = Promise.withResolvers();
    const release = Promise.withResolvers();
    let reads = 0;
    let pending;
    const hold = (route) => {
      if (!delayRequest(route.request()) || ++reads > 1) return route.continue();
      pending = route.fetch().then(async (response) => {
        ready.resolve((await response.json()).settings[0].value);
        await route.fulfill((await release.promise) ?? { response });
      });
      return pending;
    };
    await page.mouse.move(0, 0);
    await page.route(path, hold);
    try {
      await page.goto(review.items[0].url);
      await point(page, "twice(local)", "twice");
      assert.equal(await ready.promise, value);
      assert.equal(reads, 1, "hover requested the setting again");
      assert.equal(await card.count(), 0, "card appeared before startup settings");
      await check(async (options) => {
        const loaded = page.waitForResponse((r) => delayRequest(r.request()));
        release.resolve(options);
        await (await loaded).finished();
      });
    } finally {
      release.resolve();
      await pending;
      await page.unroute(path, hold);
    }
  };
  await changeDelay(page, 2500);
  try {
    await held(2500, async (release) => {
      const start = await page.evaluate(() => performance.now());
      await point(page, "math.compute", "compute");
      await release();
      assert.equal(await card.count(), 0);
      await card.waitFor();
      assert.ok((await page.evaluate(() => performance.now())) - start >= 2500);
      assert.equal(await card.locator(".documentation").textContent(), "Adds 2 to <value> 🍐");
    });
    await held(2500, async (release) => {
      await changeDelay(page, 0);
      await card.waitFor();
      await release();
      await point(page, "math.compute", "compute");
      assert.equal(await card.count(), 1, "stale startup response replaced the live setting");
    });
    await held(0, async (release) => {
      await page.mouse.move(0, 0);
      await release();
      await page.waitForFunction(() => !CSS.highlights.has("follow"));
      assert.equal(await card.count(), 0);
    });
    for (const options of [undefined, { status: 503 }]) {
      await held(0, async (release) => {
        await release(options);
        await card.waitFor();
        assert.equal(await card.locator(".documentation").textContent(), "Doubles the argument.");
      });
    }
  } finally {
    await page.mouse.move(0, 0);
  }
}

export async function followNames(page) {
  const press = (key) => page.keyboard.press(key);
  const marked = (name) =>
    page.waitForFunction(
      (name) => CSS.highlights.get("follow")?.values().next().value?.toString() === name,
      name,
    );
  const active = (path, side, line) =>
    page
      .locator(
        `.code[aria-label="${path}"] .row.active[data-active=${side}] [data-side=${side}] .number`,
      )
      .filter({ hasText: new RegExp(`^${line}$`) })
      .first()
      .waitFor();
  const requests = [];
  const listen = (req) => {
    if (req.url().endsWith("/owner/navigation")) requests.push(req.postDataJSON().action);
  };
  page.on("request", listen);
  try {
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
    const card = page.locator(".signature");
    const docs = card.locator(".documentation");
    await point(page, "twice(local)", "twice");
    assert.equal(await docs.textContent(), "Doubles the argument.");
    const geometry = () =>
      card.evaluate((element) => {
        const rect = element.getBoundingClientRect();
        const name = CSS.highlights.get("follow").values().next().value.getBoundingClientRect();
        return {
          beside: rect.left > name.right && rect.top <= name.bottom && rect.bottom >= name.top,
          above: rect.bottom < name.top,
          fits:
            rect.left >= 0 &&
            rect.right <= innerWidth &&
            rect.top >= 0 &&
            rect.bottom <= innerHeight,
        };
      });
    // The desktop can be narrower than its requested size. Measure the
    // space after the text in this short, fully visible unified file.
    const space = await page.locator(".code").evaluate((code) => {
      const text = document.createRange();
      const ends = Array.from(code.querySelectorAll(".source"), (line) => {
        text.selectNodeContents(line);
        return text.getBoundingClientRect().right;
      });
      return code.getBoundingClientRect().left + code.clientWidth - Math.max(...ends);
    });
    const unified = await geometry();
    // The side card needs its 16px offset, 320px width and 8px margin.
    assert.ok(
      unified.fits && (space >= 16 + 320 + 8 ? unified.beside : unified.above),
      JSON.stringify({ space, ...unified }),
    );
    await point(page, "math.compute", "local");
    assert.equal(await docs.count(), 0);
    assert.match(await card.textContent(), /Scoped/);
    await press("s");
    await point(page, "math.compute", "compute");
    assert.equal(await docs.textContent(), "Adds 2 to <value> 🍐");
    assert.equal(await docs.locator("*").count(), 0);
    await point(page, "math.compute", "compute", "base");
    assert.equal(await docs.textContent(), "Adds 1 to <value> 🍐");
    const split = await geometry();
    assert.ok(split.fits && (split.above || split.beside));
    await page.locator(".signature").filter({ hasText: "function compute" }).waitFor();
    await press("v");
    await page.locator(".peek").filter({ hasText: "return value + 1" }).waitFor();
    assert.equal(await card.count(), 0);
    await point(page, "math.compute", "local", "head");
    await page.getByRole("button", { name: "Open definition" }).click();
    await active("lib.ts", "base", 2);
    await page.goBack();
    await active("main.ts", "base", 5);
    await marked("compute");
    await press("g");
    await active("lib.ts", "base", 2);
    await press("Alt+ArrowLeft");
    await active("main.ts", "base", 5);
    await press("s");
    await page.locator(".code:not(.split) .source").first().waitFor();
    await press("Alt+ArrowRight");
    await active("lib.ts", "base", 2);
    assert.ok(await page.locator(".code.split").isVisible());
    await marked("compute");
    await point(page, "return value", "value");
    await press("g");
    await active("lib.ts", "head", 3);
    const banner = page.locator(".banner");
    assert.equal(await banner.textContent(), "Scoped · head · line 3");
    await page.goBack();
    await active("lib.ts", "head", 4);
    await marked("value");
    assert.equal(await banner.count(), 0);
    await page.goForward();
    await active("lib.ts", "head", 3);
    await marked("value");
    assert.equal(await banner.textContent(), "Scoped · head · line 3");
    await page.locator(".item.current").filter({ hasText: "main.ts" }).waitFor();
    await press("b");
    await page.mouse.dblclick(...(await point(page, "math.compute", "compute")));
    await point(page, "math.compute", "local");
    await press("g");
    await active("lib.ts", "head", 3);
    await page.goBack();
    await active("main.ts", "head", 5);
    await marked("compute");
    await press("g");
    await active("lib.ts", "head", 3);
    await page.goBack();
    await active("main.ts", "head", 5);
    await point(page, "math.compute", "compute");
    const mod = process.platform === "darwin" ? "Meta" : "Control";
    await page.keyboard.down(mod);
    await page.mouse.down();
    await page.mouse.up();
    await page.keyboard.up(mod);
    await active("lib.ts", "head", 3);
    assert.ok(!requests.includes("definition"));
    await page.goBack();
    await active("main.ts", "head", 5);
    await point(page, "math.compute", "local");
    await press("g");
    await active("main.ts", "head", 4);
    await press("ArrowRight");
    assert.match(await card.textContent(), /Scoped/);
    await press("g");
    await active("main.ts", "head", 3);
    await page
      .locator("[data-side=head]")
      .filter({ hasText: "remote()" })
      .locator(".number")
      .hover();
    assert.equal(await page.evaluate(() => CSS.highlights.has("follow")), false);
    await point(page, "remote()", "remote");
    await press("g");
    await page
      .locator(".followMessage")
      .filter({ hasText: "Defined outside this repository" })
      .waitFor();
    for (const [name, n] of [
      ["find", 2],
      ["only", 1],
    ]) {
      await point(page, `obj.${name}`, name);
      await press("g");
      await page.locator(".locations .provenance").filter({ hasText: "Best matches" }).waitFor();
      assert.equal(await page.locator(".results button").count(), n);
      assert.equal(await page.locator(".code").getAttribute("aria-label"), "main.ts");
      await page.getByRole("button", { name: "Close locations" }).click();
    }
    await page.mouse.dblclick(...(await point(page, "math.compute", "compute")));
    assert.equal(await card.count(), 0, "selecting a word hides its card");
    await point(page, "math.compute", "local");
    assert.equal(await card.count(), 0);
    await press("w");
    await page.locator(".locations .provenance").filter({ hasText: "Syntactic uses" }).waitFor();
    const hits = await page.locator(".results button").allTextContents();
    assert.match(hits[0], /Changed/);
    assert.match(hits[1], /uses\.ts/);
    const more = page.getByRole("button", { name: "More uses" });
    await more.click();
    await page.locator(".locationHeader").getByText("69", { exact: true }).waitFor();
    await press("Shift+F8");
    await active("uses.ts", "head", 68);
    await page.goBack();
    await active("main.ts", "head", 5);
    await marked("compute");
    await page.goForward();
    await active("uses.ts", "head", 68);
    await marked("compute");
    await press("Shift+F8");
    await active("uses.ts", "head", 67);
    await page.goBack();
    await active("uses.ts", "head", 68);
    assert.match(await banner.textContent(), /Syntactic uses · head · line 68/);
    await page.goForward();
    await active("uses.ts", "head", 67);
    assert.match(await banner.textContent(), /Syntactic uses · head · line 67/);
    await page.getByRole("button", { name: "Close locations" }).click();
    const code = page.locator(".code");
    await code.evaluate(async (el) => {
      el.scrollTop = 0;
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    });
    await code.locator("#row-1 [data-side=head] .source").waitFor();
    const position = await point(page, "compute(1)", "compute");
    await docs.waitFor();
    await pointBeforeScrollEvent(code, position, 0, 3);
    assert.equal(await docs.count(), 1);
    assert.equal(await docs.textContent(), "Adds 2 to <value> 🍐");
    await code.evaluate((el) => {
      el.scrollTop = 100;
    });
    await card.waitFor({ state: "hidden" });
    await press("b");
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
  } finally {
    page.off("request", listen);
  }
}

// Keep the same file open while changing the snapshots behind it.
export async function followExploration(page, { repo, review }) {
  const press = (key) => page.keyboard.press(key);
  const at = async (name, ref) => {
    const picker = page.getByRole("button", { name, exact: true });
    await picker.click();
    const search = page.getByPlaceholder("Search…");
    await search.fill(ref);
    await search.press("Enter");
    await picker.filter({ hasText: ref }).waitFor();
  };
  const peek = async (side, n) => {
    await point(page, "math.compute", "compute", side);
    await press("v");
    await page
      .locator(".peek")
      .filter({ hasText: `return value + ${n}` })
      .waitFor();
    await press("Escape");
  };
  await at("At", "earlier");
  await at("Compare with", "main");
  await page.locator(".code.split").waitFor();
  await peek("base", 2);
  await peek("head", 1);
  assert.equal(new URL(page.url()).pathname.split("/")[2], review.review_id);

  const id = await page.evaluate(
    async (path) => {
      const { owner } = await import("/session.js");
      const response = await owner("explore", { path });
      return (await response.json()).exploration_id;
    },
    join(repo, "main.ts"),
  );
  assert.match(id, /^[a-f0-9]{64}$/);
  await page.goto(`${new URL(page.url()).origin}/#explore=${id}`);
  await page.getByRole("button", { name: "Compare with" }).filter({ hasText: "None" }).waitFor();
  await peek("head", 2);
  await at("Compare with", "earlier");
  await page.locator(".code .base").first().waitFor();
  await peek("base", 1);
  await press("z");
  await page.getByRole("button", { name: "Whole file" }).waitFor();
  await point(page, "math.compute", "compute", "base");
  await press("g");
  await page.locator('.code[aria-label="lib.ts"] .row.active[data-active=base]').waitFor();
  await page.goBack();
  await page.getByRole("button", { name: "Whole file" }).waitFor();
  await page.locator('.code[aria-label="main.ts"] .row.active[data-active=base]').waitFor();
  await press("z");
  await page.getByRole("button", { name: "Changes only" }).waitFor();
  await press("d");
  await page.getByRole("button", { name: "Compare with" }).filter({ hasText: "None" }).waitFor();
  await point(page, "math.compute", "compute");
  const previous = page.url();
  // A live change outside this file replaces its answers, too.
  writeFileSync(
    join(repo, "lib.ts"),
    "export function compute(value: number) { return value + 3; }\n",
  );
  await page.waitForURL((url) => url.hash.startsWith("#explore=") && url.href !== previous, {
    timeout: 10000,
  });
  await peek("head", 3);
}

// Point at the new position before the browser delivers the scroll event.
async function pointBeforeScrollEvent(scroller, [x, y], dx, dy) {
  await scroller.evaluate(
    async (el, [x, y, dx, dy]) => {
      const scrolled = new Promise((resolve) =>
        el.addEventListener("scroll", resolve, { once: true }),
      );
      const left = el.scrollLeft;
      const top = el.scrollTop;
      const moves = el.contains(document.elementFromPoint(x, y));
      el.scrollBy(dx, dy);
      if (el.scrollTop === top && el.scrollLeft === left) throw Error("Expected to scroll");
      const clientX = moves ? x - (el.scrollLeft - left) : x;
      const clientY = moves ? y - (el.scrollTop - top) : y;
      document
        .elementFromPoint(clientX, clientY)
        .dispatchEvent(new PointerEvent("pointermove", { clientX, clientY, bubbles: true }));
      await scrolled;
    },
    [x, y, dx, dy],
  );
}

// Keep the same rows mounted while the long first line enters the viewport.
async function scrollPlacement(page, review) {
  const original = page.viewportSize();
  try {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(review.items[4].url);
    const code = page.locator('.code[aria-label="scroll.ts"]');
    const offset = await code.locator("#row-0").evaluate(async (row) => {
      const host = row.closest(".code");
      host.scrollTop = row.offsetHeight + 1;
      await new Promise((resolve) => host.addEventListener("scroll", resolve, { once: true }));
      return host.scrollTop;
    });
    const [x, y] = await point(page, "const due", "price");
    const card = await page.locator(".signature:not(.aboveSource)").elementHandle();
    await pointBeforeScrollEvent(code, [x, y], 0, -offset);
    const compact = () =>
      card.evaluate((el) => (el.isConnected ? el.classList.contains("aboveSource") : null));
    assert.equal(await compact(), true, "the first line needs a compact card");
    await pointBeforeScrollEvent(code, [x, y + offset], 0, offset);
    assert.equal(await compact(), false, "space beside the code is available again");
  } finally {
    await page.setViewportSize(original);
  }
}

// Wheel into a gap before the opening range. The previous calculation
// leaves room beside it, but the longer comment needs a compact card.
async function latePlacement(page, review, compact) {
  const original = page.viewportSize();
  const release = Promise.withResolvers();
  const path = "**/owner/file_rows";
  const hold = async (route) => {
    const { path, offset } = route.request().postDataJSON();
    if (path === "late.ts" && offset != null && offset < 200) await release.promise;
    await route.continue();
  };
  await page.route(path, hold);
  try {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(review.items[3].url);
    const code = page.locator('.code[aria-label="late.ts"]');
    await code.locator("#row-200").waitFor();
    const wrapped = await code.evaluate((el) => el.classList.contains("wrap"));
    if (wrapped !== compact) await page.keyboard.press("y");
    const active = page.locator(compact ? ".code.wrap" : ".code:not(.wrap)");
    const top = await active.evaluate((el) => el.scrollTop);
    await active.hover();
    await page.mouse.wheel(0, compact ? -350 : -150);
    await page.waitForFunction((top) => document.querySelector(".code").scrollTop < top, top);
    const [, y] = await point(page, "total + fee", "fee");
    const card = await page.locator(".signature:not(.aboveSource)").elementHandle();
    release.resolve();
    await active.locator("#row-199").waitFor();
    const result = await card.evaluate((el) => {
      const ink = document.createRange();
      ink.selectNodeContents(document.querySelector("#row-199 .source"));
      const name = CSS.highlights.get("follow").values().next().value.getBoundingClientRect();
      return {
        connected: el.isConnected,
        compact: el.classList.contains("aboveSource"),
        gap: el.getBoundingClientRect().left - ink.getBoundingClientRect().right,
        y: name.top + name.height / 2,
      };
    });
    assert.ok(result.connected);
    assert.ok(Math.abs(result.y - y) < 1);
    assert.equal(result.compact, compact);
    if (!compact) assert.equal(result.gap, 16);
    if (wrapped !== compact) await page.keyboard.press("y");
  } finally {
    release.resolve();
    await page.unroute(path, hold);
    await page.setViewportSize(original);
  }
}

// Loading wrapped rows above a range adjusts the scroll offset to keep the
// pointed line in place. The reader hasn't scrolled away from the name.
async function anchoredDocumentation(page, review) {
  const wrapped = await page.locator(".code.wrap").count();
  const path = "**/owner/file_rows";
  const release = Promise.withResolvers();
  const hold = async (route) => {
    const input = route.request().postDataJSON();
    if (input.path === "range.ts" && input.offset != null && input.offset < 200)
      await release.promise;
    await route.continue();
  };
  if (!wrapped) await page.keyboard.press("y");
  await page.locator(".code.wrap").waitFor();
  await page.route(path, hold);
  try {
    await page.goto(review.items[2].url);
    const code = page.locator('.code.wrap[aria-label="range.ts"]');
    await code.waitFor();
    await point(page, "function fee", "fee");
    const docs = page.locator(".signature .documentation");
    await docs.waitFor();
    const before = await code.evaluate((el) => el.scrollTop);
    release.resolve();
    await code.locator("#row-198").waitFor({ state: "attached" });
    const after = await code.evaluate(async (el) => {
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      return el.scrollTop;
    });
    assert.ok(after > before, "wrapped rows above the name were measured");
    assert.equal(await docs.count(), 1);
    assert.equal(await docs.textContent(), "Computes the fee.");
    // A split view scrolls each long source line independently.
    await page.keyboard.press("y");
    await page.locator(".code:not(.wrap)").waitFor();
    const split = await page.locator(".code.split").count();
    if (!split) await page.keyboard.press("s");
    const source = page.locator(".code.split #row-200 [data-side=head] .source");
    await source.waitFor();
    const [taxX] = await point(page, "function fee", "tax");
    const position = await point(page, "function fee", "fee");
    await docs.waitFor();
    await page.mouse.move(0, 0);
    const other = page.locator(".code.split #row-198 [data-side=head] .source");
    await pointBeforeScrollEvent(other, position, 29, 0);
    assert.equal(await docs.count(), 1, "another line scrolled before pointing at fee");
    await page.mouse.move(0, 0);
    await pointBeforeScrollEvent(source, position, 24, 0);
    assert.equal(await docs.count(), 1);
    // Pointer capture sends the last move to the viewer instead of the
    // source. A one-pixel drag stays in the same character.
    const [x, y] = await point(page, "function fee", "fee");
    await page.mouse.move(x - 2, y);
    await page.mouse.down();
    await page.mouse.move(x - 1, y);
    await page.mouse.up();
    await docs.waitFor();
    // Scrolling this line changes the name under the stationary pointer.
    await source.evaluate((el, dx) => el.scrollBy(dx, 0), taxX - position[0]);
    await page.locator(".signature").waitFor({ state: "hidden" });
    await page.keyboard.press("v");
    await page.locator(".peek").filter({ hasText: "return 2" }).waitFor();
    await page.keyboard.press("Escape");
    if (!split) await page.keyboard.press("s");
  } finally {
    release.resolve();
    await page.unroute(path, hold);
    if (wrapped) await page.keyboard.press("y");
  }
}

// Replay a cold index's provisional answers. Each new poll proves the viewer
// has processed the previous page, even when nothing on screen changed.
async function refreshedDocumentation(tab, review) {
  await changeDelay(tab, 5000);
  // Give the replay its own clock so no other viewer's timers advance.
  const context = tab.context();
  const page = await context.browser().newPage({ storageState: await context.storageState() });
  const file = "**/owner/file_rows";
  const navigation = "**/owner/navigation";
  const polls = Array.from({ length: 3 }, () => Promise.withResolvers());
  let index = 0;
  await page.clock.install();
  await page.route(file, async (route) => {
    const input = route.request().postDataJSON();
    if (!input.navigation || input.path !== "main.ts") return route.continue();
    const response = await route.fetch();
    const [rows, tail] = (await response.text()).trim().split("\n");
    const links = JSON.parse(tail);
    links.head.pending = true;
    await route.fulfill({ response, body: `${rows}\n${JSON.stringify(links)}\n` });
  });
  await page.route(navigation, async (route) => {
    const { action, side, path } = route.request().postDataJSON();
    if (action !== "links" || side !== "head" || path !== "main.ts") return route.continue();
    polls[index++].resolve(route);
  });
  try {
    await page.goto(review.items[0].url);
    const card = page.locator(".signature");
    const first = await polls[0].promise;
    const response = await first.fetch();
    const batch = await response.json();
    await point(page, "twice(local)", "twice");
    await page.clock.fastForward(4000);
    assert.equal(await card.count(), 0);
    await first.fulfill({ response, json: { ...batch, pending: true } });
    const second = await polls[1].promise;
    await page.clock.fastForward(1000);
    assert.equal(await card.count(), 1, "refresh restarted the delay");
    const visible = await card.elementHandle();
    await second.fulfill({ response, json: { ...batch, pending: true } });
    const third = await polls[2].promise;
    assert.ok(await visible.evaluate((node) => node.isConnected), "refresh replaced the card");
    await changeDelay(page, 0);
    batch.docs = batch.docs.map((doc) => (doc === "Doubles the argument." ? "Updated." : doc));
    await third.fulfill({ response, json: batch });
    await card.filter({ hasText: "Updated." }).waitFor();
  } finally {
    await page.close();
    await tab.bringToFront();
  }
}

// Split a real file response before the pointed name, then pause a
// subsequent lookup until the pointer has moved to another identifier.
export async function lateAnswers(page, review) {
  await refreshedDocumentation(page, review);
  await scrollPlacement(page, review);
  await latePlacement(page, review, false);
  await latePlacement(page, review, true);
  await anchoredDocumentation(page, review);
  let resumed = false;
  const file = "**/owner/file_rows";
  const navigation = "**/owner/navigation";
  const pause = Promise.withResolvers();
  const release = Promise.withResolvers();
  await page.route(file, async (route) => {
    const input = route.request().postDataJSON();
    if (!input.navigation || input.path !== "main.ts") return route.continue();
    const response = await route.fetch();
    const [rows, tail] = (await response.text()).trim().split("\n");
    const links = JSON.parse(tail);
    links.head = { links: [], pending: true, incomplete: true, next: null };
    await route.fulfill({ response, body: `${rows}\n${JSON.stringify(links)}\n` });
  });
  await page.route(navigation, async (route) => {
    const { action, side, offset } = route.request().postDataJSON();
    if (action === "links" && side === "head") {
      if (offset) {
        resumed = true;
        return route.continue();
      }
      const response = await route.fetch();
      const batch = await response.json();
      if (!batch.pending) {
        batch.links = batch.links.slice(0, 2);
        batch.next = 2;
      }
      return route.fulfill({ response, json: batch });
    }
    if (action === "definition") {
      const response = await route.fetch();
      pause.resolve();
      await release.promise;
      return route.fulfill({ response });
    }
    return route.continue();
  });
  try {
    await page.goto(review.items[0].url);
    await point(page, "obj.find", "find");
    assert.equal(resumed, true);
    await page.keyboard.press("g");
    await pause.promise;
    await point(page, "math.compute", "compute");
    assert.equal(await page.locator(".documentation").textContent(), "Adds 2 to <value> 🍐");
    release.resolve();
    await page.keyboard.press("v");
    await page.locator(".peek").filter({ hasText: "return value + 2" }).waitFor();
    assert.equal(await page.locator(".locations").count(), 0);
    await page.keyboard.press("Escape");
    await page.mouse.dblclick(
      ...(await page.evaluate(() => {
        const rect = CSS.highlights.get("follow").values().next().value.getBoundingClientRect();
        return [rect.x + rect.width / 2, rect.y + rect.height / 2];
      })),
    );
    await point(page, "math.compute", "local");
    await page.keyboard.press("g");
    await page.locator('.code[aria-label="lib.ts"] .row.active[data-active=head]').waitFor();
    await delayedDocumentation(page);
  } finally {
    release.resolve();
    await page.unroute(file);
    await page.unroute(navigation);
  }
}

// Force a narrow wrapped view and use the same live setting as the CLI.
async function delayedDocumentation(page) {
  const original = page.viewportSize();
  const card = page.locator(".signature");
  const wrapped = await page.locator(".code.wrap").count();
  try {
    await changeDelay(page, 400);
    await page.setViewportSize({ width: 480, height: 540 });
    // A narrow layout closes the file tree on the media query event. While
    // it still covers the code, the previous jump can keep the name underlined.
    await page.locator("aside").waitFor({ state: "hidden" });
    if (!wrapped) await page.keyboard.press("y");
    await page.locator(".code.wrap").waitFor();
    await point(page, "function compute", "compute");
    assert.equal(await card.count(), 0);
    await card.waitFor();
    assert.equal(await card.locator(".documentation").textContent(), "Adds 2 to <value> 🍐");
    // A short declaration should still identify the function in a narrow
    // pane. Checking textContent alone misses an ellipsis after "export".
    const signature = card.locator("code");
    assert.match(await signature.textContent(), /function compute/);
    assert.ok(
      await signature.evaluate(
        (e) => e.scrollHeight <= e.clientHeight + 1 && e.scrollWidth <= e.clientWidth + 1,
      ),
    );
    assert.ok(
      await card.evaluate((element) => {
        const box = element.getBoundingClientRect();
        const name = CSS.highlights.get("follow").values().next().value.getBoundingClientRect();
        return box.left >= 0 && box.right <= innerWidth && box.top >= 0 && box.bottom < name.top;
      }),
    );
    await page.mouse.move(0, 0);
    await changeDelay(page, 0);
    await point(page, "function compute", "compute");
    assert.equal(await card.count(), 1);
  } finally {
    if (!wrapped) await page.keyboard.press("y");
    await page.setViewportSize(original);
  }
}

export async function bundledReferences(page, { review, repo }, window) {
  const original = window ? await window.evaluate((w) => w.getSize()) : page.viewportSize();
  const resize = (width, height) =>
    window
      ? window.evaluate((w, size) => w.setSize(...size), [width, height])
      : page.setViewportSize({ width, height });
  const card = page.locator(".signature");
  const dialog = page.locator("dialog.reference[open]");
  const press = (key) => page.keyboard.press(key);
  const requests = [];
  const listen = (req) => {
    const { origin, pathname } = new URL(req.url());
    if (
      origin !== new URL(page.url()).origin ||
      /\/assets\/|\/navigation$|\/file_rows$/.test(pathname)
    )
      requests.push(pathname);
  };
  const explore = async (file) => {
    const id = await page.evaluate(
      async (path) => {
        const { owner } = await import("/session.js");
        return (await (await owner("explore", { path })).json()).exploration_id;
      },
      join(repo, file),
    );
    await page.mouse.move(0, 0);
    await page.goto(`${new URL(page.url()).origin}/#explore=${id}`);
    await page.locator(`.code[aria-label="${file}"] .source`).first().waitFor();
  };
  const open = async (key, expected, back) => {
    const before = page.url();
    await press(key);
    await dialog.waitFor();
    assert.equal(await dialog.evaluate((node) => node.classList.contains("quick")), key === "v");
    assert.match(await dialog.locator(".refHead").textContent(), /CPython 3\.14\.10/);
    assert.match(await dialog.locator(".refActive").textContent(), expected);
    if (key === "v") {
      await dialog.getByText("Open source").click();
      await page.locator(".reference:not(.quick)").waitFor();
      assert.match(await dialog.locator(".refActive").textContent(), expected);
    }
    if (back === "Back") await dialog.getByText("Back", { exact: true }).click();
    else await press(back);
    await dialog.waitFor({ state: "hidden" });
    assert.equal(page.url(), before);
    assert.ok(await page.locator('.code[aria-label="sales.py"]').isVisible());
  };
  try {
    await resize(1440, 900);
    await page.goto(review.items[5].url);
    await page.locator('.code[aria-label="sales.py"] .source').first().waitFor();
    if (await page.locator(".code.split").count()) await press("s");
    await page.locator(".code:not(.split)").waitFor();
    await point(page, "total =", "sum");
    await card.waitFor();
    assert.equal(await card.locator("code").textContent(), "sum(iterable, /, start=0)");
    assert.match(await card.textContent(), /return the total/);
    const compact = () => card.evaluate((node) => node.classList.contains("aboveSource"));
    assert.equal(await compact(), false);
    page.on("request", listen);
    await point(page, "count =", "len");
    assert.match(await card.textContent(), /len\(obj, \/\)/);
    assert.deepEqual(requests, []);
    await open("g", /builtin_len\(/, "Alt+ArrowLeft");
    page.off("request", listen); // Switching to split layout loads new rows.
    await press("s");
    await page.locator(".code.split").waitFor();
    await point(page, "total =", "sum", "base");
    page.on("request", listen);
    await open("v", /builtin_sum_impl\(/, "Escape");
    await point(page, "average =", "mean");
    assert.match(await card.textContent(), /arithmetic mean/);
    await open("g", /def mean\(data\)/, "Back");
    await point(page, "center =", "middle", "base");
    assert.match(await card.textContent(), /statistics.mean/);
    await point(page, "center =", "middle");
    assert.match(await card.textContent(), /statistics.median/);
    await open("v", /def median\(data\)/, "Escape");
    page.off("request", listen);
    assert.equal(requests.length, 2, JSON.stringify(requests));
    assert.match(requests[0], /\/assets\/bltinmodule/);
    assert.match(requests[1], /\/assets\/statistics/);
    await point(page, "total =", "sum");
    await press("w");
    await page.locator(".locations .provenance").filter({ hasText: "Syntactic uses" }).waitFor();
    assert.equal(await dialog.count(), 0);
    await page.getByRole("button", { name: "Close locations" }).click();
    await point(page, "return sum", "sum");
    assert.match(await card.textContent(), /Scoped/);
    await point(page, "return sorted", "sorted");
    await press("g");
    await page.locator(".followMessage").filter({ hasText: "Defined outside" }).waitFor();
    await press("Escape");
    await press("s");
    await page.locator(".code:not(.split)").waitFor();

    await resize(610, 900);
    await explore("sales.py");
    if (!window) await changeDelay(page, 400);
    const start = await page.evaluate(() => performance.now());
    await point(page, "total =", "sum");
    if (!window) assert.equal(await card.count(), 0);
    await card.waitFor();
    if (!window) assert.ok((await page.evaluate(() => performance.now())) - start >= 400);
    assert.equal(await compact(), true);
    await card.locator(".provenance").filter({ hasText: "CPython 3.14.10" }).waitFor();
    await open("g", /builtin_sum_impl\(/, "Escape");
    if (!window) await changeDelay(page, 0);

    const rustCard = async (name, narrow) => {
      const form =
        name === "chars"
          ? "str::chars(&self) -> Chars<'_>"
          : "Iterator::count(self) -> usize where Self: Sized";
      assert.equal(await card.locator("code").textContent(), form);
      assert.equal(await card.locator(".provenance").textContent(), "Rust 1.95");
      assert.match(await card.locator(".documentation").textContent(), /Unicode scalar values/);
      assert.equal(await compact(), narrow);
      assert.ok(
        await card
          .locator("code, .documentation")
          .evaluateAll((parts) =>
            parts.every(
              (part) =>
                part.scrollHeight <= part.clientHeight + 1 &&
                part.scrollWidth <= part.clientWidth + 1,
            ),
          ),
      );
    };
    await resize(1440, 900);
    await page.goto(review.items[6].url);
    await point(page, ".chars()", "chars");
    await rustCard("chars", false);
    requests.length = 0;
    page.on("request", listen);
    await point(page, "label.chars()", "count", "base");
    await rustCard("count", false);
    await point(page, ".count()", "count");
    await rustCard("count", false);
    await moveToName(page, "data.chars()", "chars", "head");
    await card.waitFor({ state: "hidden" });
    assert.deepEqual(requests, []);
    page.off("request", listen);
    await point(page, ".chars()", "chars");
    await press("g");
    await page.locator(".followMessage").filter({ hasText: "Rust standard library" }).waitFor();
    assert.equal(await dialog.count(), 0);
    await press("Escape");

    // Both files are unchanged. On the head, the package library changes
    // and the caller of include! imports a competing str.
    for (const item of [review.items[7], review.items[8]]) {
      await page.goto(item.url);
      await page.locator(`.code[aria-label="${item.path}"] .source`).first().waitFor();
      if (!(await page.locator(".code.split").count())) await press("s");
      await page.locator(".code.split").waitFor();
      await point(page, "fn width", "usize");
      await card.waitFor();
      for (const method of ["chars", "count"]) {
        await point(page, "description.chars()", method, "base");
        await card.locator(".provenance").filter({ hasText: "Rust 1.95" }).waitFor();
        assert.ok((await card.locator("code").textContent()).includes(`::${method}(`));
        await moveToName(page, "description.chars()", method, "head");
        await card.waitFor({ state: "hidden" });
      }
    }
    await press("s");
    await page.locator(".code:not(.split)").waitFor();

    await resize(610, 900);
    await explore("labels.rs");
    if (!window) await changeDelay(page, 400);
    await point(page, ".count()", "count");
    if (!window) assert.equal(await card.count(), 0);
    await card.waitFor();
    await rustCard("count", true);
    if (!window) await changeDelay(page, 0);
    await point(page, ".chars()", "chars");
    await rustCard("chars", true);
  } finally {
    page.off("request", listen);
    await resize(...(window ? original : [original.width, original.height]));
  }
}
