import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { examples, formattedExamples } from "./documentation.mjs";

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
  const calls = Array.from({ length: 50 }, (_, i) => `tally(${i + 1});`);
  calls[15] = `const args = { name: '${"q ".repeat(69)}', fn: tally(16) };`;
  file("locations.ts", ["function tally(x:number){return x;}", ...calls].join("\n"));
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
  file(
    "opening.rs",
    Array.from({ length: 5000 }, (_, i) =>
      i < 6 ? `//${" words".repeat(34)}` : `// line ${i + 1}`,
    ).join("\n"),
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
  for (const { path, source } of examples) file(path, source.join("\n"));
  const counts = Array.from({ length: 50 }, (_, i) => `countCalls(${i + 1});`);
  counts[49] += ` // ${"detail ".repeat(90)}`;
  for (const n of [1, 2]) {
    if (n === 2) file("words.md", "Words here.\n".repeat(80));
    const state = Array.from({ length: 1000 }, (_, i) => `// state ${i + 1}`);
    state[340] += " detail".repeat(18);
    state[429] += " detail".repeat(400);
    if (n === 1) {
      state.splice(790, 0, ...Array(120).fill("// deleted"));
      state.splice(596, 0, "// old A", "// old B", "// old C", "// old D");
    }
    file("global_state.rs", state.join("\n"));
    const price = n === 1 ? "itemPrice" : "unitPrice";
    file("contrast.ts", `const cost = order.${price};\nconst sum = order.${price};\n`);
    counts[6] = `            countCalls(${n === 1 ? 0 : 7});`;
    file(
      "dropped.ts",
      [
        `function dropped3(i:number){return i+${n};}`,
        "dropped3(0);",
        ...(n === 1 ? ["                dropped3(8);"] : []),
        ...Array(35).fill("dropped3(1);"),
      ].join("\n"),
    );
    if (n === 2)
      file(
        "tall.ts",
        [
          `const item2 = "${"hello ".repeat(40)}";`,
          "const item2extra = 42;",
          "console.log(item2);",
        ].join("\n"),
      );
    file(
      "counts.ts",
      [
        `function countCalls(i:number){return i+${n};}`,
        ...counts,
        ...Array(1148).fill("// intervening lines"),
        "countCalls(1199);",
        "countCalls(1200);",
      ].join("\n"),
    );
    file(
      "wrapped.ts",
      [
        "let obj: any;",
        ...Array(4).fill("// space"),
        ...Array(35).fill(`obj.runQuery$withSignature(${n});`),
      ].join("\n"),
    );
    file(
      "unresolved.ts",
      [
        "function runTask(api: any) {",
        ...Array(15).fill("api.loadData();"),
        `const ${n === 1 ? "opts" : "args"} = { name: '${"q ".repeat(65)}', fn: api.loadData() };`,
        ...Array(44).fill("api.loadData();"),
        "}",
      ].join("\n"),
    );
    file("reader.ts", `export function readTitle() { return ${n}; }`);
    file(
      "calls.ts",
      [
        "import * as mod from './reader';",
        ...Array(15).fill("// space"),
        `const ${n === 1 ? "opts" : "args"} = { name: '${"q ".repeat(65)}', fn: mod.readTitle() };`,
        ...Array(18).fill("mod.readTitle();"),
      ].join("\n"),
    );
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
      ...examples.map(({ path }) => ({ path })),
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

async function nameBox(scope, line, name, side) {
  const source = scope.locator(`[data-side=${side}] .source`).filter({ hasText: line }).first();
  return source.evaluate((node, name) => {
    const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    for (let text = walker.nextNode(); text; text = walker.nextNode()) {
      const i = text.data.indexOf(name);
      if (i < 0) continue;
      const range = document.createRange();
      range.setStart(text, i);
      range.setEnd(text, i + name.length);
      const box = range.getBoundingClientRect();
      const fragments = [...range.getClientRects()]
        .filter((r) => r.width && r.height)
        .map((r) => [r.left + r.width / 2, r.top + r.height / 2]);
      return { x: box.left + box.width / 2, top: box.top, bottom: box.bottom, fragments };
    }
    throw Error("No such name in source");
  }, name);
}

async function moveToName(page, line, name, side, scope = page.locator(".code")) {
  const { x, top, bottom } = await nameBox(scope, line, name, side);
  const y = (top + bottom) / 2;
  await page.mouse.move(x, y);
  return [x, y];
}

export async function point(page, line, name, side = "head", scope = page.locator(".code")) {
  const position = await moveToName(page, line, name, side, scope);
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

// Compare the text as well as the scroller. Near EOF a docked list also
// clamps scrollTop when it closes, even if no result was visited.
async function readingPosition(page) {
  return page.locator(".code").evaluate(async (code) => {
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const bounds = (node) => {
      const { x, y, width, height } = node.getBoundingClientRect();
      return [x, y, width, height];
    };
    const line = document.createRange();
    line.selectNodeContents(code.querySelector(".row.active [data-side=head] .source"));
    return {
      viewport: bounds(code),
      offset: [code.scrollLeft, code.scrollTop],
      line: bounds(line),
      selected: Array.from(CSS.highlights.get("selection") ?? [], String),
    };
  });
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
    assert.ok(await card.locator(".declaration .t-keyword").count());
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
    const closeList = page.getByRole("button", { name: "Close locations" });
    const checkOverlay = async (before) => {
      assert.deepEqual(await readingPosition(page), before);
      const [x, y, width, height] = before.viewport;
      const pane = await page.locator(".locations").boundingBox();
      assert.ok(pane.x > x && pane.x < x + width && pane.y >= y);
      assert.ok(pane.y + pane.height <= y + height && pane.width < width);
    };
    for (const [name, key, n] of [
      ["find", "g", 2],
      ["only", "v", 1],
    ]) {
      await point(page, `obj.${name}`, name);
      const before = await readingPosition(page);
      await press(key);
      await page.locator(".locations .provenance").filter({ hasText: "Best matches" }).waitFor();
      assert.equal(await page.locator(".results button").count(), n);
      assert.equal(await page.locator(".code").getAttribute("aria-label"), "main.ts");
      await checkOverlay(before);
      if (key === "v") await press("Escape");
      else await closeList.click();
      await closeList.waitFor({ state: "hidden" });
      assert.deepEqual(await readingPosition(page), before);
    }
    await page.mouse.dblclick(...(await point(page, "math.compute", "compute")));
    assert.equal(await card.count(), 0, "selecting a word hides its card");
    await point(page, "math.compute", "local");
    assert.equal(await card.count(), 0);
    const selection = await readingPosition(page);
    assert.deepEqual(selection.selected, ["compute"]);
    await press("w");
    await page.locator(".locations .provenance").filter({ hasText: "Syntactic uses" }).waitFor();
    await checkOverlay(selection);
    const hits = await page.locator(".results button").allTextContents();
    assert.match(hits[0], /Changed/);
    assert.match(hits[1], /uses\.ts/);
    const more = page.getByRole("button", { name: "More uses" });
    await more.click();
    await page.locator(".locationHeader").getByText("69", { exact: true }).waitFor();
    assert.deepEqual(await readingPosition(page), selection);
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
    await closeList.click();
    await point(page, "compute(1)", "compute", "head", page.locator(".code .row.active"));
    const end = await readingPosition(page);
    assert.ok(end.offset[1] > 0);
    await press("w");
    await more.waitFor();
    const results = page.locator(".results");
    await results.evaluate((node) => {
      node.scrollTop = node.scrollHeight;
    });
    assert.ok(await results.evaluate((node) => node.scrollTop > 0));
    await checkOverlay(end);
    await press("Escape");
    await closeList.waitFor({ state: "hidden" });
    assert.deepEqual(await readingPosition(page), end);
    // These destinations are already loaded. The viewer stays mounted when
    // the jump takes the reader from the bottom of the file to the top.
    await press("w");
    await more.waitFor();
    await results.locator("button").nth(1).click();
    for (const line of [1, 2]) {
      if (line === 2) await press("F8");
      await active("uses.ts", "head", line);
      await marked("compute");
      assert.ok(
        await page.locator(".locations").evaluate((panel) => {
          const box = panel.getBoundingClientRect();
          const name = CSS.highlights.get("follow").values().next().value.getBoundingClientRect();
          return name.bottom <= box.top || name.top >= box.bottom;
        }),
        "the results cover the highlighted destination",
      );
    }
    await closeList.click();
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
    // Return to the same query after a use list displaced its results.
    await press("Control+Shift+f");
    const field = page.getByLabel("Search in all files", { exact: true });
    await field.fill("export function only");
    await results.locator("button").first().waitFor();
    await code.focus();
    await point(page, "math.compute", "compute");
    await press("w");
    await more.waitFor();
    await closeList.click();
    await press("Control+Shift+f");
    await field.press("Enter");
    await active("extra.ts", "head", 2);
    await closeList.click();
    await page.goBack();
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
    // Start at the request boundary so the wheel exposes the same gap
    // before row 200 regardless of how much context the item opened with.
    const top = await active.evaluate((el) => {
      el.scrollTop = el.querySelector("#row-200").offsetTop;
      return el.scrollTop;
    });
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

function wordContrast() {
  // Resolve the browser's color mixes, including the translucent Find
  // highlight on top of an already highlighted changed word.
  const ctx = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  function luminance(css) {
    ctx.fillStyle = css;
    ctx.fillRect(0, 0, 1, 1);
    const [r, g, b] = Array.from(ctx.getImageData(0, 0, 1, 1).data, (byte) => {
      const x = byte / 255;
      return x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }

  const root = document.documentElement;
  const original = root.getAttribute("data-theme");
  const readings = [];
  try {
    for (const theme of [
      "One Dark",
      "GitHub Dark",
      "Dracula",
      "Nord",
      "GitHub Light",
      "Solarized Light",
    ]) {
      root.dataset.theme = theme;
      for (const side of ["head", "base"]) {
        const token = document.querySelector(`.${side} .t-property.word`);
        const word = getComputedStyle(token).backgroundColor;
        for (const highlight of ["", "::highlight(found)", "::highlight(current-match)"]) {
          const style = getComputedStyle(token, highlight);
          luminance(word);
          const background = luminance(style.backgroundColor);
          const ink = luminance(style.color);
          const contrast = (Math.max(ink, background) + 0.05) / (Math.min(ink, background) + 0.05);
          readings.push({ theme, side, highlight, contrast, background });
        }
      }
    }
  } finally {
    if (original === null) root.removeAttribute("data-theme");
    else root.dataset.theme = original;
  }
  return readings;
}

// Check the destination ink and the selected result separately. A logical
// row can be active even when the followed name is hidden by the panel.
export async function visibleDestinations(page, review, window) {
  const original = window ? await window.evaluate((w) => w.getContentSize()) : page.viewportSize();
  const resize = (width, height) =>
    window
      ? window.evaluate((w, size) => w.setContentSize(...size), [width, height])
      : page.setViewportSize({ width, height });
  const press = (key) => page.keyboard.press(key);
  const file = page.locator(".code");
  const results = page.locator(".locations .results");
  const openFile = async (width, height, wrap, path) => {
    await resize(width, height);
    await page.goto(review.items[0].url);
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
    await press("Control+p");
    await page.getByRole("textbox", { name: "Find a file" }).fill(path);
    await page.locator(".finder .option").filter({ hasText: path }).first().click();
    if (path === "words.md") {
      await page.locator(".document").waitFor();
      return;
    }
    await page.locator(`.code[aria-label="${path}"] .source`).first().waitFor();
    await file.focus();
    if (!(await file.evaluate((e) => e.classList.contains("split")))) await press("s");
    await page.locator(".code.split").waitFor();
    if ((await file.evaluate((e) => e.classList.contains("wrap"))) !== wrap) await press("y");
    await page.locator(wrap ? ".code.wrap" : ".code:not(.wrap)").waitFor();
    await file.evaluate((e) => {
      e.scrollTop = 0;
    });
    await page.mouse.move(10, 10);
  };
  const open = async (width, height, wrap, path = "locations.ts") => {
    await openFile(width, height, wrap, path);
    if (path === "reader.ts") await point(page, "function readTitle", "readTitle");
    else await point(page, "tally(2)", "tally");
    await press("w");
    await results.locator("button").first().waitFor();
  };
  async function visible(line, word = "tally") {
    await file.locator(`.row.active[data-row="${line - 1}"]`).waitFor();
    await results
      .locator(".chosen small")
      .filter({ hasText: new RegExp(`^${line}$`) })
      .waitFor();
    assert.ok(
      await results.evaluate(async (list, word) => {
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        const name = CSS.highlights.get("follow")?.values().next().value;
        if (name?.toString() !== word) return false;
        const ink = name.getBoundingClientRect();
        const row = list.querySelector(".chosen").getBoundingClientRect();
        const viewport = list.getBoundingClientRect();
        return (
          document
            .elementFromPoint(ink.left + ink.width / 2, ink.top + ink.height / 2)
            ?.closest(".code") &&
          row.top >= viewport.top - 1 &&
          row.bottom <= viewport.bottom + 1 &&
          !!document.elementFromPoint(row.left + row.width / 2, row.bottom - 2)?.closest(".chosen")
        );
      }, word),
      `hidden source or result at line ${line}`,
    );
  }
  const painted = () =>
    page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  // System fonts change the height of the toolbar. Font hinting can add
  // wraps even with the same code font. Give these tests enough room for
  // all the requested glyphs and, with a short toolbar, a full result.
  // Only enlarge a pane that cannot fit those, allowing for rounding.
  async function fitWrapped(word, resultSpace = 0) {
    await page.evaluate(() => document.fonts.ready);
    await painted();
    const { top, bottom } = await nameBox(file, word, word, "head");
    const pane = await file.evaluate((node) => node.clientHeight);
    const missing = bottom - top + resultSpace - pane;
    if (missing <= 0) return;
    const zoom = window ? await window.evaluate((w) => w.webContents.getZoomFactor()) : 1;
    const extra = Math.ceil(missing * zoom) + 2;
    if (window)
      await window.evaluate((w, extra) => {
        const [width, height] = w.getContentSize();
        w.setContentSize(width, height + extra);
      }, extra);
    else {
      const { width, height } = page.viewportSize();
      await resize(width, height + extra);
    }
    await painted();
  }
  async function visibleMatch(line, word = "countCalls", side = "head") {
    const active = file.locator(`.row.active[data-row="${line - 1}"]`);
    await active.waitFor();
    await painted();
    const name = await nameBox(active, word, word, side);
    assert.ok(
      await file.evaluate(
        (code, { x, top, bottom, fragments }) =>
          [[x, top + 1], ...fragments, [x, bottom - 1]].every(
            ([cx, cy]) => document.elementFromPoint(cx, cy)?.closest(".code") === code,
          ),
        name,
      ),
      `the list hid the match on line ${line}`,
    );
    assert.ok(await results.isVisible());
  }
  async function goToLine(line) {
    await press("Control+g");
    await page.getByLabel("Line number").fill(String(line));
    await press("Enter");
    await visibleMatch(line);
  }
  async function uses() {
    await page.mouse.click(...(await point(page, "function countCalls", "countCalls")));
    await press("w");
    await results.locator("button").first().waitFor();
  }
  async function findWithUses(query) {
    await press("Control+f");
    await page.getByLabel("Search in the file", { exact: true }).fill(query);
    await page.locator(".findBar").getByText("0 / 1", { exact: true }).waitFor();
    await uses();
  }
  const card = page.locator(".findBar");
  async function checkFindCard(input, pinned) {
    await input.waitFor();
    await painted();
    const { x, y, focused, overflow } = await input.evaluate((field, pinned) => {
      const card = field.closest(".findBar");
      const rect = card.getBoundingClientRect();
      const pane = document.querySelector(".canvas").getBoundingClientRect();
      return {
        x: rect.left + rect.width / 2 - (pinned ? pane.left + pane.width / 2 : innerWidth / 2),
        y: pinned
          ? Math.max(0, rect.bottom - pane.top)
          : rect.top + rect.height / 2 - innerHeight / 2,
        focused: document.activeElement === field,
        overflow: card.scrollWidth - card.clientWidth,
      };
    }, pinned);
    assert.ok(focused, "Find should accept typing immediately");
    assert.ok(Math.abs(x) < 2 && Math.abs(y) < 2, JSON.stringify({ x, y, pinned }));
    assert.equal(overflow, 0);
  }
  const reading = () =>
    file.evaluate((code) => {
      const box = (el) => {
        const { x, y, width, height } = el.getBoundingClientRect();
        return [x, y, width, height];
      };
      return [code.scrollTop, code.scrollLeft, ...box(code), ...box(code.querySelector(".source"))];
    });
  try {
    await openFile(1280, 840, true, "counts.ts");
    const beforeFind = await reading();
    await press("Control+f");
    const local = page.getByLabel("Search in the file", { exact: true });
    await checkFindCard(local, false);
    assert.deepEqual(await reading(), beforeFind);
    await local.fill("countCalls(4)");
    await card.getByRole("button", { name: "Match case" }).click();
    await card.getByText("0 / 1", { exact: true }).waitFor();
    assert.deepEqual(await reading(), beforeFind);
    await press("Escape");
    await card.waitFor({ state: "detached" });
    assert.deepEqual(await reading(), beforeFind);
    await press("Control+f");
    await checkFindCard(local, false);
    assert.equal(
      await local.evaluate((el) => el.value.slice(el.selectionStart, el.selectionEnd)),
      "countCalls(4)",
    );
    // Enter can arrive while the text is still waiting for the search to start.
    await local.fill("countCalls(1199)");
    await press("Enter");
    await file.locator('.row.active[data-row="1199"]').waitFor();
    await checkFindCard(local, true);
    const atMatch = await reading();
    await press("Control+f");
    await checkFindCard(local, false);
    await card.getByRole("button", { name: "Match case" }).click();
    await press("Escape");
    await card.waitFor({ state: "detached" });
    assert.deepEqual(await reading(), atMatch);

    // Opening the full source must keep the same search and selected hit.
    for (const [path, word] of [
      ["words.md", "Words"],
      ["counts.ts", "countCalls"],
    ]) {
      await openFile(1280, 840, false, path);
      if (path === "counts.ts") {
        await page.getByRole("button", { name: "Changes only" }).click();
        await page.getByRole("button", { name: "Whole file" }).waitFor();
      }
      await press("Control+f");
      await local.fill(word);
      await card
        .locator(".findCount")
        .filter({ hasText: /^0 \/ [1-9]/ })
        .waitFor();
      const total = (await card.locator(".findCount").textContent()).split(" / ")[1];
      if (path === "words.md") {
        assert.equal(total, "80");
        assert.ok(await page.locator(".document").isVisible());
      } else assert.ok(await page.getByRole("button", { name: "Whole file" }).isVisible());
      for (const [key, i] of [
        ["Enter", 1],
        ["Enter", 2],
        ["Shift+Enter", 1],
      ]) {
        await press(key);
        await file.locator(".row.active").waitFor();
        await checkFindCard(local, true);
        assert.equal(await card.locator(".findCount").textContent(), `${i} / ${total}`);
        assert.equal(
          await page.evaluate(() =>
            CSS.highlights.get("current-match")?.values().next().value?.toString(),
          ),
          word,
        );
      }
    }

    await openFile(1280, 840, false, "contrast.ts");
    await press("Control+f");
    const price = page.getByLabel("Search in the file", { exact: true });
    await price.fill("Price");
    await page.waitForFunction(() => CSS.highlights.get("found")?.size >= 2);
    await price.press("Enter");
    await page.waitForFunction(() => CSS.highlights.get("current-match")?.size === 1);
    const colors = await page.evaluate(wordContrast);
    for (const sample of colors) assert.ok(sample.contrast >= 4.5, JSON.stringify(sample));
    // Each side retains separate changed-word, Find and current-match backgrounds.
    for (let i = 0; i < colors.length; i += 3) {
      assert.equal(new Set(colors.slice(i, i + 3).map((c) => c.background)).size, 3);
    }
    await press("Escape");

    // A draft in the head gutter sits directly beneath the first result.
    await openFile(520, 385, false, "counts.ts");
    await file.locator('[data-row="7"] [data-side=head] .source').hover();
    await press("c");
    await page.locator(".blurb textarea").fill("Keep this draft");
    await press("Escape");
    const draft = file.locator(".marker.draft");
    await draft.waitFor();
    await uses();
    const overlap = await draft.evaluate((marker) => {
      const box = marker.getBoundingClientRect();
      const first = document.querySelector(".results button");
      const row = first.getBoundingClientRect();
      const top = Math.max(box.top, row.top);
      const bottom = Math.min(box.bottom, row.bottom);
      if (top >= bottom) throw Error("Expected the draft under the first result");
      const x = box.left + box.width / 2;
      const y = (top + bottom) / 2;
      if (document.elementFromPoint(x, y)?.closest("button") !== first)
        throw Error("The marker intercepted the first result");
      return [x, y];
    });
    await page.mouse.move(...overlap);
    await page.mouse.wheel(0, 54);
    await page.waitForFunction(() => document.querySelector(".results").scrollTop > 0);
    assert.equal(await file.evaluate((code) => code.scrollTop), 0);
    await results.evaluate((list) => {
      list.scrollTop = 0;
    });
    await page.mouse.click(...overlap);
    await visible(2, "countCalls");
    assert.equal(await page.locator(".blurb").count(), 0);

    // The name wraps below the start of the first line. Its columns
    // have to survive the trip from repository search to the viewer.
    await openFile(520, 385, true, "counts.ts");
    await press("Control+Shift+f");
    const all = page.getByLabel("Search in all files", { exact: true });
    await checkFindCard(all, false);
    await all.fill("countCalls");
    await results.locator("button").first().waitFor();
    await press("Enter");
    await results.locator(".chosen").waitFor();
    await visibleMatch(1);
    await checkFindCard(all, true);

    // Keep the first result clickable before Enter, including at 200% zoom.
    // In the shortest pane the name wraps past the bottom. Its first
    // character is already visible, but the following wrap must fit too.
    for (const [zoom, height] of [
      [1, 385],
      [2, 520],
      [2, 490],
    ]) {
      await openFile(zoom === 1 ? 520 : 600, height, true, "counts.ts");
      if (zoom === 2) {
        if (window) await window.evaluate((w) => w.webContents.setZoomFactor(2));
        else await resize(300, height / zoom);
      }
      try {
        await fitWrapped("countCalls");
        await press("Control+Shift+f");
        await all.fill("countCalls");
        const first = results.locator("button").first();
        await first.waitFor();
        await checkFindCard(all, false);
        if (zoom === 2) {
          // Keyboard focus scrolls the small card down to Directory.
          const before = await reading();
          for (let i = 0; i < 4; i++) await press("Tab");
          const directory = page.getByLabel("Directory", { exact: true });
          assert.ok(await directory.evaluate((field) => document.activeElement === field));
          await press("Control+Shift+f");
          await checkFindCard(all, false);
          assert.ok(
            await all.evaluate((field) => {
              const rect = field.getBoundingClientRect();
              return (
                field.selectionStart === 0 &&
                field.selectionEnd === field.value.length &&
                document.elementFromPoint(
                  rect.left + rect.width / 2,
                  rect.top + rect.height / 2,
                ) === field
              );
            }),
            "The selected query should be visible when reopening a scrolled Find card",
          );
          assert.deepEqual(await reading(), before);
        }
        assert.ok(
          await first.evaluate((button) => {
            const row = button.getBoundingClientRect();
            return [row.top + 1, row.bottom - 1].every(
              (y) =>
                document.elementFromPoint(row.left + row.width / 2, y)?.closest("button") ===
                button,
            );
          }),
          "Find covered the first result",
        );
        await first.click();
        await results.locator(".chosen").waitFor();
        await visibleMatch(1);
        assert.ok(await page.locator(".findBar.pinned").isVisible());
        assert.ok(
          await results.locator(".chosen").evaluate((button) => {
            const row = button.getBoundingClientRect();
            return (
              document
                .elementFromPoint(row.left + row.width / 2, row.top + row.height / 2)
                ?.closest("button") === button
            );
          }),
          "Selected result should remain reachable after docking",
        );
      } finally {
        if (zoom === 2 && window) await window.evaluate((w) => w.webContents.setZoomFactor(1));
      }
    }

    // A match can use more than half the pane and still fit. In that
    // case the list needs the spare space above the source.
    await openFile(600, 550, true, "wrapped.ts");
    if (window) await window.evaluate((w) => w.webContents.setZoomFactor(2));
    else await resize(300, 275);
    try {
      const word = "runQuery$withSignature";
      await fitWrapped(word);
      await press("Control+Shift+f");
      await all.fill(word);
      await results.locator("button").first().waitFor();
      await all.press("Enter");
      await results.locator(".chosen").waitFor();
      await visibleMatch(6, word);
    } finally {
      if (window) await window.evaluate((w) => w.webContents.setZoomFactor(1));
    }

    // A short toolbar leaves no room above the source, but the space
    // below the last wrap still fits a full selected result.
    for (const height of [350, 345, 330]) {
      await openFile(640, height, true, "tall.ts");
      await fitWrapped("hello ".repeat(40).trimEnd(), 30);
      await press("Control+Shift+f");
      await page.getByLabel("Regular expression", { exact: true }).click();
      await all.fill("^const item2 = .*");
      await results.locator("button").first().waitFor();
      await all.press("Enter");
      const chosenRow = results.locator(".chosen");
      await chosenRow.waitFor();
      await visibleMatch(1, "hello ".repeat(40).trimEnd());
      assert.ok(
        await chosenRow.evaluate((button) => {
          const row = button.getBoundingClientRect();
          const list = button.closest(".locations").getBoundingClientRect();
          return row.top >= list.top - 1 && row.bottom <= list.bottom + 1;
        }),
        "the complete selected result should fit below the match",
      );
    }

    // The retained results of an all-files search also share the pane with
    // in-file Find. They have no selected row until a result is followed.
    const sharedMatch = async (scope) => {
      await fitWrapped(
        scope === "file" ? "hello ".repeat(40).trimEnd() : `${"hello ".repeat(36)}"`,
        30,
      );
      await press("Control+Shift+f");
      await page.getByLabel("Regular expression", { exact: true }).click();
      await all.fill(scope === "file" ? "^const item2 = .*" : '(hello ){36}";$');
      const first = results.locator("button").first();
      await first.waitFor();
      if (scope === "file") {
        await press("Control+f");
        await page.getByLabel("Search in the file", { exact: true }).press("Enter");
        await page.locator(".findBar").getByText("1 / 1", { exact: true }).waitFor();
        await visibleMatch(1, "hello ".repeat(40).trimEnd());
      } else {
        // Neither gap fits one result, but shifting the source a few pixels
        // joins the two gaps and leaves all the matching wraps in view.
        await first.click();
        await results.locator(".chosen").waitFor();
        await visibleMatch(1, `${"hello ".repeat(36)}"`);
      }
      assert.ok(
        await first.evaluate((button) => {
          const row = button.getBoundingClientRect();
          return [row.top + 1, row.bottom - 1].every(
            (y) =>
              document.elementFromPoint(row.left + row.width / 2, y)?.closest("button") === button,
          );
        }),
        "a whole result must be clickable beside a fitting match",
      );
    };
    for (const scope of ["file", "all"]) {
      await openFile(640, scope === "file" ? 345 : 320, true, "tall.ts");
      await sharedMatch(scope);
      if (!window) continue;
      // At 200% the scroll can require half a CSS pixel. At 125% the
      // available gap and needed movement can differ by roundoff.
      // At 110% and 175% a result fits only with the painted borders.
      // At 300% the match and pane start on the same device pixel.
      const sizes = [
        [1280, scope === "file" ? 647 : 607, 2],
        [704, scope === "file" ? 353 : 331, 1.1],
        [1120, scope === "file" ? 560 : 525, 1.75],
        [1920, scope === "file" ? 961 : 901, 3],
      ];
      if (scope === "file") sizes.push([800, 404, 1.25], [800, 400, 1.25]);
      for (const [width, height, zoom] of sizes) {
        await openFile(width, height, true, "tall.ts");
        await window.evaluate((w, factor) => w.webContents.setZoomFactor(factor), zoom);
        try {
          await painted();
          await sharedMatch(scope);
        } finally {
          await window.evaluate((w) => w.webContents.setZoomFactor(1));
        }
      }
    }

    // A change can resolve to the base side only after its row is loaded.
    await openFile(520, 385, true, "dropped.ts");
    await page.mouse.click(...(await point(page, "function dropped3", "dropped3")));
    await press("w");
    await results.locator("button").first().waitFor();
    await press("Alt+ArrowDown");
    await visibleMatch(3, "dropped3", "base");

    // A single match can wrap over more than a screen of source.
    await openFile(520, 385, true, "tall.ts");
    await press("Control+Shift+f");
    await page.getByLabel("Regular expression", { exact: true }).click();
    const query = page.getByLabel("Search in all files", { exact: true });
    await query.fill("^const item2.*");
    await results.locator("button").first().waitFor();
    await query.press("Escape");
    await press("F8");
    await results.locator(".chosen").waitFor({ state: "attached" });
    await visibleMatch(1, "item2");
    assert.ok(
      await results.evaluate((list) => {
        const row = list.querySelector(".chosen").getBoundingClientRect();
        const panel = list.closest(".locations").getBoundingClientRect();
        return (
          row.top >= panel.top &&
          row.bottom <= panel.bottom &&
          !!document.elementFromPoint(row.left + row.width / 2, row.bottom - 2)?.closest(".chosen")
        );
      }),
      "the wrapped match collapsed the results",
    );

    // Neither of these moves the Where used cursor.
    for (const wrap of [false, true]) {
      await openFile(520, 385, wrap, "counts.ts");
      await findWithUses("countCalls(4)");
      await press("Enter");
      await visibleMatch(5);
      await goToLine(1);
      if (wrap) {
        await goToLine(8);
        await goToLine(51);
        assert.ok(
          await results.evaluate((list) => {
            const panel = list.closest(".locations").getBoundingClientRect();
            const first = list.querySelector("button").getBoundingClientRect();
            return first.top >= panel.top && first.bottom <= panel.bottom;
          }),
          "a very long wrapped line collapsed the list",
        );
      }
      await goToLine(1200);
    }

    // A fresh file has the offset but no rendered row at the far end.
    // Find must move the list on the first jump there, just like Go to line.
    await openFile(1280, 840, true, "counts.ts");
    await findWithUses("countCalls(1199)");
    await press("Enter");
    await visibleMatch(1200);

    // The keyboard can change the active row without moving the list cursor.
    // Check a wrapped, indented change and the first visit to an uncached page.
    for (const wrap of [false, true]) {
      await openFile(520, 385, wrap, "counts.ts");
      await uses();
      await press("Alt+ArrowDown");
      await visibleMatch(8);
      await press("Home");
      await visibleMatch(1);
      await press("End");
      await visibleMatch(1201);
    }

    // A newer jump can finish during either the lookup or the page read.
    for (const [stage, key, newer] of [
      ["page", "F8", 2],
      ["page", "Control+g", 4],
      ["lookup", "F8", 2],
      ["lookup", "Control+g", 4],
      ["page", "Home", 1],
      ["page", "Alt+ArrowDown", 8],
      ["page", "Shift+ArrowDown", 3],
    ]) {
      const path = "**/owner/file_rows";
      const destination = (req) => {
        const { path, offset, limit } = req.postDataJSON();
        return path === "counts.ts" && offset < 1200 && offset + limit >= 1200;
      };
      const hold = (req) =>
        req.url().endsWith("/owner/file_rows") &&
        (stage === "lookup" ? req.postDataJSON().lines?.[0][0] === 1200 : destination(req));
      const release = Promise.withResolvers();
      const held = Promise.withResolvers();
      const wait = async (route) => {
        if (hold(route.request())) {
          held.resolve();
          await release.promise;
        }
        await route.continue();
      };
      // Install routing before opening the file. Wait for the paused request
      // itself, so a response cannot slip through while routing is enabled.
      await page.route(path, wait);
      try {
        await openFile(520, 385, true, "counts.ts");
        await findWithUses("countCalls(1199)");
        if (key !== "F8" && key !== "Control+g") {
          await press("F8");
          await visible(2, "countCalls");
        }
        await press("Enter");
        const timeout = setTimeout(() => held.reject(Error(`Missing Find ${stage}`)), 5000);
        await held.promise.finally(() => clearTimeout(timeout));
        if (key === "Control+g") await goToLine(newer);
        else {
          await press(key);
          if (key === "F8") await visible(2, "countCalls");
          else await visibleMatch(newer);
        }
        const loaded = page.waitForResponse(
          (r) => r.url().endsWith("/owner/file_rows") && destination(r.request()),
        );
        release.resolve();
        await (await loaded).finished();
        await painted();
        assert.equal(
          await file.locator(".row.active [data-side=head] .number").textContent(),
          String(newer),
          `a late Find ${stage} replaced ${key}'s jump to line ${newer}`,
        );
        if (key === "Shift+ArrowDown")
          assert.ok(await page.evaluate(() => CSS.highlights.get("selection")?.size > 0));
      } finally {
        release.resolve();
        await page.unroute(path, wait);
      }
    }

    await open(1280, 840, false);
    await press("Shift+F8");
    await visible(51);
    await open(1280, 840, true);
    await press("Escape");
    await page.mouse.dblclick(...(await point(page, "tally(16)", "tally")));
    await point(page, "tally(16)", "args");
    await press("w");
    await page.locator(".locationHeader").filter({ hasText: "Where used · tally" }).waitFor();
    assert.ok(
      await file.evaluate((code) => {
        const selected = CSS.highlights.get("selection")?.values().next().value;
        if (selected?.toString() !== "tally") return false;
        const box = selected.getBoundingClientRect();
        return (
          document
            .elementFromPoint((box.left + box.right) / 2, box.bottom - 1)
            ?.closest(".code") === code
        );
      }),
      "the selected name takes precedence over the pointer on a wrapped line",
    );
    await results
      .locator("button")
      .filter({ has: page.locator("small").filter({ hasText: /^17$/ }) })
      .click();
    await visible(17);
    // Keyboard movement can highlight a name with no hover information.
    await openFile(1280, 840, true, "unresolved.ts");
    // Right steps through parsed names once the file's links have arrived.
    // Before that, it can also stop at words inside the quoted string.
    await point(page, "function runTask", "api");
    await press("Home");
    for (let i = 0; i < 16; i++) await press("ArrowDown");
    for (let i = 0; i < 5; i++) await press("ArrowRight");
    await press("w");
    await page.locator(".locationHeader").filter({ hasText: "Where used · loadData" }).waitFor();
    assert.ok(
      await file.evaluate((code) => {
        const name = CSS.highlights.get("selection")?.values().next().value;
        if (name?.toString() !== "loadData") return false;
        const box = name.getBoundingClientRect();
        return [box.top + 1, box.bottom - 1].every(
          (y) =>
            document.elementFromPoint((box.left + box.right) / 2, y)?.closest(".code") === code,
        );
      }),
      "the list covered the unresolved keyboard target",
    );
    // Either the source or the destination can be painted before its links.
    let heldPath = "locations.ts";
    const release = Promise.withResolvers();
    const wait = async (route) => {
      const input = route.request().postDataJSON();
      if (input.path !== heldPath || input.side !== "head" || input.action !== "links")
        return route.continue();
      await release.promise;
      await route.continue();
    };
    const pending = async (route) => {
      const input = route.request().postDataJSON();
      if (input.path !== heldPath || !input.navigation) return route.continue();
      const response = await route.fetch();
      const [rows, tail] = (await response.text()).trim().split("\n");
      const links = JSON.parse(tail);
      links.head = { links: [], pending: true, incomplete: true, next: null };
      await route.fulfill({ response, body: `${rows}\n${JSON.stringify(links)}\n` });
    };
    await page.route("**/owner/file_rows", pending);
    await page.route("**/owner/navigation", wait);
    try {
      await openFile(520, 385, true, heldPath);
      const box = await nameBox(file, "tally(5)", "tally", "head");
      await page.mouse.move(box.x, box.bottom - 1);
      await press("w");
      await results.locator("button").first().waitFor();
      assert.ok(
        await file.evaluate(
          (code, { x, top, bottom }) =>
            !CSS.highlights.has("follow") &&
            [top + 1, bottom - 1].every(
              (y) => document.elementFromPoint(x, y)?.closest(".code") === code,
            ),
          box,
        ),
        "the list clipped the pointed name before links arrived",
      );
      // The name crosses a visual line at a word boundary. Hold the
      // file's links back while the individual lookup completes.
      heldPath = "wrapped.ts";
      await openFile(520, 385, true, heldPath);
      const pieces = await file
        .locator('.row[data-row="5"] [data-side="head"] .source')
        .evaluate((node) => {
          const name = "runQuery$withSignature";
          const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
          for (let t = walker.nextNode(); t; t = walker.nextNode()) {
            const start = t.data.indexOf(name);
            if (start < 0) continue;
            const range = document.createRange();
            range.setStart(t, start);
            range.setEnd(t, start + name.length);
            return [...range.getClientRects()].map((r) => r.toJSON());
          }
          throw Error("Missing wrapped method");
        });
      assert.ok(pieces.length > 1);
      await page.mouse.move(pieces[0].left + 24, pieces[0].top + 6);
      await press("w");
      await results.locator("button").first().waitFor();
      assert.ok(
        await file.evaluate(
          (code, pieces) =>
            !CSS.highlights.has("follow") &&
            pieces.every(({ left, right, top, bottom }) =>
              [left + 1, right - 1].every((x) =>
                [top + 1, bottom - 1].every(
                  (y) => document.elementFromPoint(x, y)?.closest(".code") === code,
                ),
              ),
            ),
          pieces,
        ),
        "the result list covered part of a wrapped identifier",
      );
      heldPath = "calls.ts";
      await open(1280, 840, true, "reader.ts");
      await press("F8");
      await page.locator('.code[aria-label="calls.ts"] .row.active[data-row="16"]').waitFor();
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(r)));
      assert.equal(await page.evaluate(() => CSS.highlights.has("follow")), false);
      release.resolve();
      await page.waitForFunction(
        () => CSS.highlights.get("follow")?.values().next().value?.toString() === "readTitle",
      );
      await visible(17, "readTitle");
    } finally {
      release.resolve();
      await page.unroute("**/owner/file_rows", pending);
      await page.unroute("**/owner/navigation", wait);
    }
    await open(520, 385, false);
    for (let line = 2; line <= 11; line++) {
      await press("F8");
      await visible(line);
    }
    await open(520, 385, false);
    await press("Escape");
    const [x, y] = await point(page, "tally(5)", "tally");
    // Trigger at the bottom of a glyph. The panel must clear its whole height.
    await page.mouse.move(x, y + 7);
    await press("w");
    await results.locator("button").first().waitFor();
    assert.ok(
      await file.evaluate((code) => {
        const box = CSS.highlights.get("follow")?.values().next().value?.getBoundingClientRect();
        return (
          box &&
          document.elementFromPoint((box.left + box.right) / 2, box.top + 1)?.closest(".code") ===
            code
        );
      }),
      "the list clipped the top of the pointed name",
    );
  } finally {
    await resize(...(window ? original : [original.width, original.height]));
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
    assert.ok(await dialog.locator(".refIntro .t-function").count());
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
    assert.equal(await card.locator(".declaration .t-function").textContent(), "sum");
    assert.equal(await card.locator(".declaration .t-number").textContent(), "0");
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
    await formattedExamples(page, review, resize, point);
  } finally {
    page.off("request", listen);
    await resize(...(window ? original : [original.width, original.height]));
  }
}
