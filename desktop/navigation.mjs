import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { examples, formattedExamples, openAfterPoll } from "./documentation.mjs";
import { change, changes, motion } from "./installation.mjs";
import { comparison, editorReady, routesApply } from "./responses.mjs";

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
  // The parser reads no name in the last line of each. An index can have one.
  file("extra.ts", "export function find() {}\nexport function only() {}\n// find\n");
  file("more.ts", "export function find() {}\n// find\n");
  // The index skips a file with a line over 16 KiB. It spells only marked_total.
  file("skipped.py", `# ${"x".repeat(16 << 10)}\nmarked_total = 0\n`);
  mkdirSync(join(repo, "lib"));
  file("lib/core.py", "def lonely():\n    pass\n");
  file("lib/user.py", `# ${"x".repeat(16 << 10)}\nfrom core import lonely\n\nlonely()\n`);
  file("lib/skipped.css", `/* ${"x".repeat(16 << 10)} */\na { --my-colour: red; }\n`);
  file(
    "ledger.py",
    [
      "def marked_total():",
      '    """Spelled in a skipped file."""',
      "",
      "",
      "def clean_total():",
      '    """Spelled in no skipped file."""',
      "",
    ].join("\n"),
  );
  file(
    "ledger_use.py",
    "from ledger import marked_total, clean_total\n\nmarked_total()\nclean_total()\n",
  );
  file(
    "tokens.css",
    ":root {\n  /* The page. */\n  --paper: white;\n  --ink: black;\n}\n.dark { --ink: white; }\n",
  );
  file("page.scss", "body {\n  background: var(--paper);\n  color: var(--ink);\n}\n");
  file("print.ts", "import { receipt } from './receipt';\nreceipt(order);");
  file(
    "receipt.ts",
    [
      "function subtotal(n: number) { return n * 2; }",
      "export function receipt(order: any) {",
      "  // totals",
      "  /* 🍐 */ const amount = subtotal(order.net);",
      "  return order.deduct(amount);",
      "}",
      `// ${"comment ".repeat(100)}`,
      ...Array(18).fill("//"),
    ].join("\n"),
  );
  for (let n = 1; n <= 7; n++)
    file(`choice${n}.ts`, `export function pick(option: Option${n}) {}\n`);
  const calls = Array.from({ length: 50 }, (_, i) => `tally(${i + 1});`);
  for (const n of [1, 2])
    file(`billing${n}.ts`, "export function deduct() {}\nexport function levy() {}\n");
  const pins = Array(72).fill("");
  pins[0] = "function lineTotal(price: number) { return price * 3; }";
  pins[1] = "function salesTax(net: number) { return net * 0.08; }";
  pins[2] = "function format(amount: number) { return amount.toFixed(2); }";
  pins[3] = "function invoice(items: any) {";
  pins[5] = "    const net = lineTotal(12);";
  pins[9] = `${" ".repeat(44)}items.deduct();`;
  pins[16] = "    const due = salesTax(net);";
  pins[18] = "    items.levy();";
  pins[27] = "    return format(net + due);";
  pins[28] = "}";
  for (let i = 30; i < 47; i++) pins[i] = `invoice(order${i});`;
  pins[48] = `// ${"detail ".repeat(100)}`;
  file("invoice.ts", pins.join("\n"));
  calls[15] = `const args = { name: '${"q ".repeat(69)}', fn: tally(16) };`;
  calls[24] = "            tally(25);";
  calls[35] = `${" ".repeat(102)}tally(36); // ${"end ".repeat(80)}`;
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
      // Leave room for the arrow when the long comment scrolls off the top.
      "",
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
  file("stock.go", 'package stock\n\nimport "errors"\n\nvar errStock = errors.New("none")\n');
  for (const { path, source } of examples) file(path, source.join("\n"));
  const counts = Array.from({ length: 50 }, (_, i) => `countCalls(${i + 1});`);
  counts[49] += ` // ${"detail ".repeat(90)}`;
  for (const n of [1, 2]) {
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
    file(
      "wide.ts",
      [
        `${"n".repeat(400)}();`,
        `${" ".repeat(200)}function far() { return 1; }`,
        `${" ".repeat(110)}far(${n});`,
        `// ${"w".repeat(5000)}`,
        ...Array(60).fill("//"),
        ...Array(n === 1 ? 1000 : 0).fill("// deleted"),
        `// ${"w".repeat(5000)}`,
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
    // A renamed file, with unchanged, removed and added lines.
    const renamed = [
      "function inner(local: number) { return local; }",
      "const value = inner(3);",
      ...Array(6).fill("// unchanged"),
      n === 1 ? "let old = inner(value);" : "let fresh = inner(value + 1);",
    ].join("\n");
    rmSync(join(repo, "rb.ts"), { force: true });
    file(n === 1 ? "rb.ts" : "rn.ts", renamed);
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
        "from shop import hollow",
        "",
      ].join("\n"),
    );
    mkdirSync(join(repo, "shop/hollow"), { recursive: true });
    file("shop/hollow/__init__.py", "");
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
        "  obj.only(); obj.pick();",
        "remote();",
        "/** Doubles the argument. */",
        "function twice(x: number) { return x * 2; }",
        "twice(local);",
        "}",
        "const $el = $; $el.on(a.b(c) && a.b(c), a.b(c) && a.b(c), $el$);",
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
      ...examples.map(({ path }) => ({ path })),
      { path: "rn.ts" },
      { path: "page.scss" },
      { path: "ledger_use.py" },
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

export async function nameBox(scope, line, name, side) {
  const source = scope.locator(`[data-side=${side}] .source`).filter({ hasText: line }).first();
  const box = await source.evaluate((node, name) => {
    // The row can be redrawn after the locator found it.
    if (!node.isConnected) return;
    const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    for (let text = walker.nextNode(); text; text = walker.nextNode()) {
      const i = text.data.indexOf(name);
      if (i < 0) continue;
      const range = document.createRange();
      range.setStart(text, i);
      range.setEnd(text, i + name.length);
      const box = range.getBoundingClientRect();
      return {
        x: box.left + box.width / 2,
        left: box.left,
        right: box.right,
        top: box.top,
        bottom: box.bottom,
      };
    }
    throw Error("No such name in source");
  }, name);
  return box ?? nameBox(scope, line, name, side);
}

export async function moveToName(page, line, name, side, scope = page.locator(".code")) {
  const { x, top, bottom } = await nameBox(scope, line, name, side);
  const y = (top + bottom) / 2;
  await page.mouse.move(x, y);
  return [x, y];
}

// The widest gap between two rows of code that follow each other. An overlap that is
// more than a trifle counts as well.
export const rowGap = (page) =>
  page.locator(".code").evaluate((code) => {
    const rows = [...code.querySelectorAll(".row")].map((row) => row.getBoundingClientRect());
    return Math.max(
      ...rows.slice(1).map((row, i) => {
        const gap = row.top - rows[i].bottom;
        return Math.max(gap, -0.1 - gap);
      }),
    );
  });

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
  // The answer to an earlier request can still be on its way.
  const loaded = page.waitForResponse(
    async (r) => delayRequest(r.request()) && (await r.json()).settings[0].value === value,
  );
  await page.evaluate(
    async ({ key, value }) => {
      const { owner } = await import("/session.js");
      const response = await owner("change_settings", { changes: [{ key, value }] });
      if (!response.ok) throw Error("Cannot change documentation delay");
    },
    { key: delayKey, value },
  );
  await loaded;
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
      top: code.scrollTop,
      line: bounds(line),
      selected: Array.from(CSS.highlights.get("selection") ?? [], String),
    };
  });
}

export async function mouseNames(page) {
  const press = (key) => page.keyboard.press(key);
  const twice = () => point(page, "twice(local)", "twice");
  const local = () => point(page, "const local", "local");
  const selected = () =>
    page.evaluate(() => Array.from(CSS.highlights.get("selection") ?? [], String).join(""));
  for (const [line, side] of [
    ["local + 1", "base"],
    ["local + 2", "head"],
  ]) {
    await page.mouse.click(...(await point(page, line, "local", side)));
    await twice();
    await press("w");
    const list = page.locator(".navigationResults");
    await list.filter({ hasText: "Where used · local · " + side }).waitFor();
    await press("Escape");
    await list.waitFor({ state: "hidden" });
  }
  await press("u");
  await page.locator('button[title="New only (u)"][aria-pressed=true]').waitFor();
  await page.mouse.click(...(await twice()));
  await local();
  assert.equal(await selected(), "twice");
  await press("u");
  await page.locator('button[title="New only (u)"][aria-pressed=false]').waitFor();
  const [x, y] = await twice();
  await page.evaluate(() => {
    document.addEventListener(
      "contextmenu",
      (e) => {
        document.body.dataset.contextmenu = e.defaultPrevented ? "taken" : "native";
        e.preventDefault();
      },
      { once: true },
    );
  });
  await page.mouse.click(x, y, { button: "right" });
  assert.equal(await page.locator("body").getAttribute("data-contextmenu"), "native");
  assert.equal(await page.locator(".locations, .findBar").count(), 0);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 18, y, { steps: 4 });
  await page.mouse.up();
  assert.match(await selected(), /^i?ce?$/);
  await page.mouse.dblclick(x, y);
  assert.equal(await selected(), "twice");
  await page.mouse.click(...(await local()));
  await point(page, "const local", "input");
  assert.equal(await selected(), "local");
  await twice();
  await page.locator(".signature .documentation").filter({ hasText: "Doubles" }).waitFor();
  assert.equal(await selected(), "local");
  await press("c");
  const draft = page.locator(".blurb");
  await draft.locator("textarea").waitFor();
  assert.match(await draft.locator(".blurbTitle b").textContent(), /head line 4 · 9–13/);
  await press("Escape");
  await draft.waitFor({ state: "hidden" });
  await twice();
  await press("w");
  const list = page.locator(".navigationResults");
  await list.filter({ hasText: "Where used · local" }).waitFor();
  await press("Escape");
  await list.waitFor({ state: "hidden" });
  assert.equal(await selected(), "local");
  await press("Escape");
  assert.equal(await selected(), "");
  await twice();
  await press("v");
  await page.locator(".peek").filter({ hasText: "function twice" }).waitFor();
  await press("Escape");
  await page.mouse.click(...(await local()));
  await page.mouse.click(...(await twice()));
  assert.equal(await selected(), "twice");
  await page.mouse.click(...(await moveToName(page, "twice(local)", "(", "head")));
  assert.equal(await selected(), "");
  await page.mouse.click(...(await twice()));
  await local();
  await press("f");
  const field = page.getByLabel("Search in the file", { exact: true });
  await field.waitFor();
  assert.equal(await field.inputValue(), "twice");
  await press("Escape");
  await page.mouse.click(...(await twice()));
  await local();
  await press("v");
  await page.locator(".peek .locationHeader").filter({ hasText: "line 10" }).waitFor();
  await press("Escape");
  await local();
  await press("g");
  await page.locator(".row.active").filter({ hasText: "function twice" }).waitFor();
}

// Exercise both kinds of selection with the browser's real copy command.
export async function clickedNames(page, review) {
  const press = (key) => page.keyboard.press(key);
  const read = () => page.evaluate(() => navigator.clipboard.readText());
  const clipboard = async (pattern) => {
    let text = await read();
    for (let i = 0; i < 60 && !pattern.test(text); i++) {
      await frames(page);
      text = await read();
    }
    assert.match(text, pattern);
    return text;
  };
  const copy = async (expected) => {
    await press("ControlOrMeta+c");
    await clipboard(expected);
  };
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  try {
    const selectTwice = async () => {
      await page.goto(review.items[0].url);
      await page.mouse.click(...(await point(page, "twice(local)", "twice")));
    };
    const peekTwice = async () => {
      await selectTwice();
      await press("v");
      return page.locator(".peek .excerpt code").filter({ hasText: "twice(local)" });
    };
    await selectTwice();
    const mod = process.platform === "darwin" ? "Meta" : "Control";
    await page.keyboard.down(mod);
    try {
      await page.mouse.click(...(await point(page, "math.compute", "local")));
    } finally {
      await page.keyboard.up(mod);
    }
    await page.locator(".code .row.active").filter({ hasText: "const local" }).waitFor();
    // In Peek too, where a press beside the names says so. A row of a list
    // that has the focus does not take the click.
    await selectTwice();
    await press("w");
    const focused = page.locator(".navigationResults .results button").first();
    await focused.waitFor();
    await page.locator(".code").focus();
    await press("v");
    const direct = page.locator(".peek .excerpt code").filter({ hasText: "twice(local)" });
    await direct.waitFor();
    await focused.focus();
    await page.keyboard.down(mod);
    try {
      const beside = await textBox(direct, ";");
      await page.mouse.click(beside.right - 1, beside.y);
      await page.getByText("Point at a name in Peek.", { exact: true }).waitFor();
      const name = await textBox(direct, "local");
      await page.mouse.click((name.left + name.right) / 2, name.y);
    } finally {
      await page.keyboard.up(mod);
    }
    await page.locator(".code .row.active").filter({ hasText: "const local" }).waitFor();
    await page.locator(".peek").waitFor({ state: "hidden" });

    const line = await peekTwice();
    const end = await textBox(line, ";");
    await page.mouse.click((end.left + end.right) / 2, end.y);
    const local = await textBox(line, "local");
    await page.mouse.move((local.left + local.right) / 2, local.y);
    await press("f");
    const field = page.getByLabel("Search in the file", { exact: true });
    await field.waitFor();
    assert.equal(await field.inputValue(), "local");

    // Shift-click extends the native drag across syntax spans in Peek.
    const excerptLine = await peekTwice();
    const first = await textBox(excerptLine, "twice");
    const last = await textBox(excerptLine, "local");
    await page.mouse.move(first.left + 1, first.y);
    await page.mouse.down();
    await page.mouse.move(first.right - 1, first.y, { steps: 5 });
    await page.mouse.up();
    await page.keyboard.down("Shift");
    try {
      await page.mouse.click(last.right - 1, last.y);
    } finally {
      await page.keyboard.up("Shift");
    }
    assert.equal(await page.evaluate(() => String(getSelection())), "twice(local");
    await press("f");
    await field.waitFor();
    assert.equal(await field.inputValue(), "twice(local");

    // Scrolling suspends a click, but a native drag is still copyable.
    const scrollAndCopy = async (clicked) => {
      const excerpt = page.locator(".peek .excerpt");
      const top = await excerpt.evaluate((el) => {
        const { scrollTop } = el;
        el.style.maxHeight = "3rem";
        el.scrollTop = el.scrollHeight;
        return scrollTop;
      });
      await frames(page);
      await page.evaluate(() => navigator.clipboard.writeText("untouched"));
      await press("ControlOrMeta+c");
      await frames(page);
      assert.equal(await read(), clicked ? "untouched" : "local");
      await excerpt.evaluate((el, top) => {
        el.style.maxHeight = "";
        el.scrollTop = top;
      }, top);
      await frames(page);
      await copy(/^local$/);
    };
    const drag = await textBox(await peekTwice(), "local");
    await page.mouse.move(drag.left + 1, drag.y);
    await page.mouse.down();
    await page.mouse.move(drag.right - 1, drag.y, { steps: 5 });
    await page.mouse.up();
    await scrollAndCopy(false);
    assert.equal(await page.evaluate(() => CSS.highlights.get("selection")?.size), 0);

    for (const key of ["v", "g"]) {
      const box = await textBox(await peekTwice(), "local");
      await page.mouse.click((box.left + box.right) / 2, box.y);
      await copy(/^local$/);
      assert.equal(await page.evaluate(() => CSS.highlights.get("selection")?.size), 0);
      await press("w");
      const row = page.locator(".navigationResults .results button").first();
      await row.hover();
      assert.match(await row.textContent(), /math.compute/);
      await press(key);
      if (key === "v")
        await page.locator(".peek .locationHeader").filter({ hasText: "line 5" }).waitFor();
      else await page.locator(".code .row.active").filter({ hasText: "math.compute" }).waitFor();
    }
    const clicked = await textBox(await peekTwice(), "local");
    await page.mouse.click((clicked.left + clicked.right) / 2, clicked.y);
    await scrollAndCopy(true);

    await page.goto(review.items[0].url);
    await page.locator(".code .source").first().waitFor();
    await press("Control+p");
    await page.getByRole("combobox", { name: "Find a file" }).fill("invoice.ts");
    await page.locator(".finder .option").filter({ hasText: "invoice.ts" }).first().click();
    await page.mouse.click(...(await point(page, "lineTotal(12)", "lineTotal")));
    await copy(/^lineTotal$/);
    const code = page.locator(".code");
    await code.evaluate((el) => el.scrollTo(0, el.scrollHeight));
    await frames(page);
    await point(page, "invoice(order46)", "invoice");
    await press("l");
    const reference = await clipboard(/invoice\.ts:47 @/);
    await press("ControlOrMeta+c");
    await frames(page);
    assert.equal(await read(), reference);
    await code.evaluate((el) => el.scrollTo(0, 0));
    await frames(page);
    await copy(/^lineTotal$/);
  } finally {
    await page.context().clearPermissions();
  }
}

// The box of the nth occurrence of text in an element's text.
const textBox = (scope, text, nth = 0) =>
  scope.evaluate(
    (node, { text, nth }) => {
      const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
      const nodes = [];
      for (let t = walker.nextNode(); t; t = walker.nextNode()) nodes.push(t);
      const whole = nodes.map((t) => t.data).join("");
      let at = -1;
      for (let i = 0; i <= nth; i++) at = whole.indexOf(text, at + 1);
      const place = (offset) => {
        for (const t of nodes) {
          if (offset <= t.data.length) return [t, offset];
          offset -= t.data.length;
        }
      };
      const range = document.createRange();
      range.setStart(...place(at));
      range.setEnd(...place(at + text.length));
      const box = range.getBoundingClientRect();
      return { left: box.left, right: box.right, y: (box.top + box.bottom) / 2 };
    },
    { text, nth },
  );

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
    // f searches the file for the pointed name, whole word and with its case,
    // from that occurrence, without moving the code.
    const still = () => nameBox(page.locator(".code"), "twice(local)", "local", "head");
    const before = await still();
    await point(page, "twice(local)", "local");
    await press("f");
    const bar = page.locator(".findBar");
    // The occurrence under the pointer is the current match.
    await page.waitForFunction(({ x, top }) => {
      const match = CSS.highlights.get("current-match")?.values().next().value;
      const box = match?.getBoundingClientRect();
      return (
        match?.toString() === "local" &&
        box.left < x &&
        x < box.right &&
        Math.abs(box.top - top) < 1
      );
    }, before);
    assert.equal(await bar.getByLabel("Search in the file").inputValue(), "local");
    for (const option of ["Match case", "Whole word"])
      assert.equal(await bar.getByLabel(option).getAttribute("aria-pressed"), "true");
    assert.ok(Math.abs((await still()).top - before.top) < 1);
    await press("Escape");
    await bar.waitFor({ state: "detached" });
    // f on a name or selection that starts or ends with punctuation or $:
    // the occurrence it was pressed on is current, of all its occurrences.
    const query = bar.getByLabel("Search in the file");
    const findFrom = async (text, count) => {
      await press("f");
      await page.waitForFunction(
        ({ text, count }) => {
          const match = CSS.highlights.get("current-match")?.values().next().value;
          const status = document.querySelector(".findBar")?.textContent ?? "";
          return match?.toString() === text && status.includes(`1 / ${count}`);
        },
        { text, count },
      );
      assert.equal(await query.inputValue(), text);
      await press("Escape");
      await bar.waitFor({ state: "detached" });
    };
    const line = page
      .locator("[data-side=head] .source")
      .filter({ hasText: "const $el = $;" })
      .first();
    const hover = async (box) => page.mouse.move((box.left + box.right) / 2, box.y);
    await hover(await textBox(line, "$el"));
    await findFrom("$el", 2);
    await hover(await textBox(line, "$", 1));
    await findFrom("$", 1);
    const twin = "a.b(c) && a.b(c)";
    const pair = await textBox(line, twin);
    const y = pair.y;
    await page.mouse.move(pair.left + 2, y);
    await page.mouse.down();
    await page.mouse.move(pair.right - 2, y, { steps: 4 });
    await page.mouse.up();
    await findFrom(twin, 2);
    // A selection keeps every match the word boundary finds, also beside $.
    const call = await textBox(line, "el.on");
    await page.mouse.move(call.left + 1, call.y);
    await page.mouse.down();
    await page.mouse.move(call.right - 1, call.y, { steps: 4 });
    await page.mouse.up();
    await findFrom("el.on", 1);
    // In Peek of the open file, the name under the pointer is current too.
    await point(page, "twice(local)", "twice");
    await press("v");
    const peeked = page.locator(".peek .excerpt code").filter({ hasText: "function twice" });
    await peeked.waitFor();
    await hover(await textBox(peeked, "twice"));
    await press("f");
    await page.waitForFunction(() => {
      const match = CSS.highlights.get("current-match")?.values().next().value;
      const row = match?.startContainer.parentElement?.closest(".row");
      const status = document.querySelector(".findBar")?.textContent ?? "";
      return (
        match?.toString() === "twice" &&
        row?.textContent.includes("function twice") &&
        status.includes("1 / 2")
      );
    });
    await press("Escape");
    await bar.waitFor({ state: "detached" });
    await press("Escape");
    await page.locator(".peek").waitFor({ state: "detached" });
    // In a comparison, f makes the pointed line's occurrence current on
    // either side: removed, added, and both columns of an unchanged line.
    const currentAt = async (y, name = "local") => {
      await press("f");
      const handle = await page.waitForFunction(
        ({ y, name }) => {
          const match = CSS.highlights.get("current-match")?.values().next().value;
          const box = match?.getBoundingClientRect();
          const status = document.querySelector(".findBar")?.textContent ?? "";
          const place = status.match(/\d+ \/ \d+/)?.[0];
          return match?.toString() === name && Math.abs((box.top + box.bottom) / 2 - y) < 4
            ? place
            : undefined;
        },
        { y, name },
      );
      const place = await handle.jsonValue();
      await press("Escape");
      await bar.waitFor({ state: "detached" });
      return place;
    };
    const removed = await point(page, "local + 1", "local", "base");
    assert.equal(await currentAt(removed[1]), "2 / 4");
    const added = await point(page, "local + 2", "local", "head");
    assert.equal(await currentAt(added[1]), "3 / 4");
    // Peek of the open file's base side, at an unchanged line.
    await point(page, "local + 1", "local", "base");
    await press("v");
    const base = page.locator(".peek[data-side=base] .excerpt code").filter({
      hasText: "const local",
    });
    await base.waitFor();
    const declared = await textBox(base, "local");
    await hover(declared);
    assert.equal(
      await currentAt(
        await nameBox(page.locator(".code"), "const local", "local", "head").then(
          (b) => (b.top + b.bottom) / 2,
        ),
      ),
      "1 / 4",
    );
    await press("Escape");
    await page.locator(".peek").waitFor({ state: "detached" });
    await press("s");
    await page.locator(".code.split .row").first().waitFor();
    for (const side of ["head", "base"]) {
      const [x, y] = await point(page, "twice(local)", "local", side);
      await page.mouse.click(x, y);
      await point(page, "function twice", "twice", side);
      assert.equal(await currentAt(y, "local"), "4 / 4");
    }
    await press("s");
    await page.locator(".code:not(.split) .row").first().waitFor();
    // Peek of either side of a renamed open file, under the old path on
    // the base side.
    await page.locator(".item .itemLink").filter({ hasText: "rn.ts" }).click();
    await page.locator('.code[aria-label="rn.ts"] .source').first().waitFor();
    const unchanged = async () => {
      const b = await nameBox(page.locator(".code"), "function inner", "inner", "head");
      return (b.top + b.bottom) / 2;
    };
    for (const [line, side, path] of [
      ["let old", "base", "rb.ts"],
      ["let fresh", "head", "rn.ts"],
    ]) {
      await point(page, line, "inner", side);
      await press("v");
      const excerpt = page
        .locator(`.peek[data-side=${side}][data-path="${path}"] .excerpt code`)
        .filter({ hasText: "function inner" });
      await excerpt.waitFor();
      await hover(await textBox(excerpt, "inner"));
      assert.equal(await currentAt(await unchanged(), "inner"), "1 / 4");
      await press("Escape");
      await page.locator(".peek").waitFor({ state: "detached" });
    }
    await page.goBack();
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
    await point(page, "twice(local)", "twice");
    const geometry = () =>
      card.evaluate((element) => {
        const rect = element.getBoundingClientRect();
        const name = CSS.highlights.get("follow").values().next().value.getBoundingClientRect();
        return {
          clear:
            rect.left > name.right ||
            rect.right < name.left ||
            rect.top > name.bottom ||
            rect.bottom < name.top,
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
    // A card that doesn't fit beside or above opens below, never on the name.
    assert.ok(split.fits && split.clear, JSON.stringify(split));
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
    await moveToName(page, "math.compute", "local", "head");
    assert.equal(await page.evaluate(() => CSS.highlights.has("follow")), false);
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
    await card.filter({ hasText: "External" }).waitFor();
    assert.match(await card.textContent(), /remote.*external/i);
    await press("g");
    await page
      .locator(".followMessage")
      .filter({ hasText: "Defined outside this repository" })
      .waitFor();
    // The hints on a card follow the keys, also when they change under an open card.
    for (const [line, name, action, key, text] of [
      ["obj.only", "only", "definition", "g", (key) => `${key} to choose`],
      ["a.b(c)", "b", "uses", "w", (key) => `No definition found · ${key} Where used`],
    ]) {
      await moveToName(page, line, name, "head");
      await card.getByText(text(key), { exact: true }).waitFor();
      await change(page, `shortcuts.${action}`, [`Alt-${key}`]);
      await card.getByText(text(`Alt-${key}`), { exact: true }).waitFor();
    }
    // Also when one change moves a key from Go to a Where used that has none.
    await change(page, "shortcuts.uses", []);
    await card.getByText("No definition found", { exact: true }).waitFor();
    await changes(page, [
      { key: "shortcuts.definition", value: [] },
      { key: "shortcuts.uses", value: ["Alt-g"] },
    ]);
    await card.getByText("No definition found · Alt-g Where used", { exact: true }).waitFor();
    await change(page, "shortcuts.definition", ["g"]);
    await change(page, "shortcuts.uses", ["w"]);
    // The notices of these changes would cover the lists. One that comes after the page
    // loaded again would, too.
    await page.locator(".messages > div").filter({ hasText: "Where used · wUndo" }).waitFor();
    await page.reload();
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
      ["pick", "g", 7],
    ]) {
      await point(page, `obj.${name}`, name);
      await card.locator(".candidateRow").first().waitFor();
      assert.equal(await card.locator(".candidateRow").count(), Math.min(5, n));
      if (n > 5) assert.match(await card.textContent(), /Showing 5 of 7/);
      const heading = n > 1 ? "Possible definitions" : "Possible definition";
      assert.equal(await card.locator(".provenance").textContent(), heading);
      const paths = await card.locator(".candidatePath bdi").allTextContents();
      const before = await readingPosition(page);
      await press(key);
      const definitions = page.locator(".locations.definitionPanel");
      await definitions.locator(".provenance").getByText(heading, { exact: true }).waitFor();
      const choices = definitions.locator(".results button.candidateRow");
      assert.equal(await choices.count(), n);
      const files = await choices.locator(".candidatePath bdi").allTextContents();
      assert.deepEqual(files.slice(0, paths.length), paths);
      // The stream holds the card's five rows. A longer list is fetched whole.
      assert.equal(requests.includes("definition"), n > 5, "Go and Peek reuse short hover lists");
      assert.equal(await page.locator(".code").getAttribute("aria-label"), "main.ts");
      await checkOverlay(before);
      if (name === "pick") {
        const pinned = await definitions.elementHandle();
        const uses = page.locator(".locations.usagePanel").filter({ hasText: "Where used · pick" });
        // A new command can replace a slow Where used lookup. The same
        // card must survive the switch, even before the first page arrives.
        const url = "**/owner/navigation";
        const hold = async (route) => {
          // Leave just the uses request paused for Go to cancel.
          if (route.request().postDataJSON().action !== "references") return route.continue();
        };
        await page.route(url, hold);
        try {
          await routesApply(page);
          await press("w");
          await uses.getByText("Finding uses…").waitFor();
          assert.ok(await uses.evaluate((el, previous) => el === previous, pinned));
          await Promise.all([
            page.waitForEvent(
              "requestfailed",
              (req) =>
                req.url().endsWith("/owner/navigation") &&
                req.postDataJSON().action === "references",
            ),
            press("g"),
          ]);
          await choices.first().waitFor();
          assert.ok(await definitions.evaluate((el, previous) => el === previous, pinned));
        } finally {
          await page.unroute(url, hold);
        }
        await press("w");
        await uses.locator(".results button").first().waitFor();
        assert.ok(await uses.evaluate((el, previous) => el === previous, pinned));
        assert.equal(await page.locator(".locations:visible, .signature:visible").count(), 1);
      }
      if (key === "v") await press("Escape");
      else await closeList.click();
      await closeList.waitFor({ state: "hidden" });
      assert.deepEqual(await readingPosition(page), before);
    }
    await page.mouse.dblclick(...(await point(page, "math.compute", "compute")));
    assert.equal(await card.count(), 0, "selecting a word hides its card");
    await moveToName(page, "math.compute", "local", "head");
    assert.equal(await page.evaluate(() => CSS.highlights.has("follow")), false);
    assert.equal(await card.count(), 0);
    const selection = await readingPosition(page);
    assert.deepEqual(selection.selected, ["compute"]);
    await press("w");
    await page.locator(".locations .provenance").filter({ hasText: "Possible uses" }).waitFor();
    await checkOverlay(selection);
    const hits = page.locator(".results button");
    assert.match(await hits.first().textContent(), /Changed/);
    assert.match(await hits.first().locator("code").textContent(), /math\.compute\(local \+ \d+\)/);
    assert.match(await hits.nth(1).getAttribute("title"), /uses\.ts/);
    assert.deepEqual(await page.locator(".results .usageFile").allTextContents(), [
      "main.ts",
      "uses.ts",
    ]);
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
    assert.match(await banner.textContent(), /Possible uses · head · line 68/);
    await page.goForward();
    await active("uses.ts", "head", 67);
    assert.match(await banner.textContent(), /Possible uses · head · line 67/);
    await closeList.click();
    await point(page, "compute(1)", "compute", "head", page.locator(".code .row.active"));
    const end = await readingPosition(page);
    assert.ok(end.top > 0);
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
          return (
            name.bottom <= box.top ||
            name.top >= box.bottom ||
            name.right <= box.left ||
            name.left >= box.right
          );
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
    await pointBeforeScrollEvent(code, position, 3);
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
    const search = page.getByLabel("Search branches, tags or commits");
    await search.fill(ref);
    await search.press("Enter");
    const landed = name === "At" ? picker : comparison(page);
    await landed.filter({ hasText: ref }).waitFor();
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
  await comparison(page).filter({ hasText: "None" }).waitFor();
  await peek("head", 2);
  await at("Compare with", "earlier");
  await page.locator(".code .base").first().waitFor();
  await peek("base", 1);
  await press("z");
  await page.getByRole("button", { name: "Changes only", pressed: true }).waitFor();
  await point(page, "math.compute", "compute", "base");
  await press("g");
  await page.locator('.code[aria-label="lib.ts"] .row.active[data-active=base]').waitFor();
  await page.goBack();
  await page.getByRole("button", { name: "Changes only", pressed: true }).waitFor();
  await page.locator('.code[aria-label="main.ts"] .row.active[data-active=base]').waitFor();
  await press("z");
  await page.getByRole("button", { name: "Whole file", pressed: true }).waitFor();
  await press("d");
  await comparison(page).filter({ hasText: "None" }).waitFor();
  await point(page, "math.compute", "compute");
  const previous = page.url();
  // A live change outside this file replaces its answers, too, once no card is open.
  await page.mouse.move(0, 0);
  writeFileSync(
    join(repo, "lib.ts"),
    "export function compute(value: number) { return value + 3; }\n",
  );
  await page.waitForURL((url) => url.hash.startsWith("#explore=") && url.href !== previous, {
    timeout: 10000,
  });
  await peek("head", 3);
  // Without an index, a use in a file that is not open shows its line too.
  await press("Escape");
  await point(page, "math.compute", "compute");
  await press("g");
  await page.locator('.code[aria-label="lib.ts"] .row.active').waitFor();
  await point(page, "function compute", "compute");
  await press("w");
  await page.locator(".usageGroup button").filter({ hasText: "math.compute(" }).waitFor();
}

// A skipped file leaves a list and "Index incomplete" only on the names it spells.
export async function skippedNames(page, review) {
  const press = (key) => page.keyboard.press(key);
  await page.goto(review.items.at(-1).url);
  await page.locator('.code[aria-label="ledger_use.py"] .source').first().waitFor();
  const card = page.locator(".signature");
  await point(page, "clean_total()", "clean_total");
  await card.locator(".documentation").filter({ hasText: "Spelled in no skipped file." }).waitFor();
  await point(page, "marked_total()", "marked_total");
  await press("g");
  const definitions = page.locator(".locations.definitionPanel");
  await definitions.filter({ hasText: "Index incomplete" }).waitFor();
  await page.getByRole("button", { name: "Close locations" }).click();
  await point(page, "clean_total()", "clean_total");
  await press("g");
  await page.locator('.code[aria-label="ledger.py"] .row.active[data-active=head]').waitFor();
  // Where no use is known, a search for the name is offered: in the skipped file
  // itself, and in a file that was read when only a skipped one uses the name.
  const field = page.getByLabel("Search in all files", { exact: true });
  for (const [path, line, name, first, last] of [
    ["skipped.py", "marked_total = 0", "marked_total", "ledger.py", "skipped.py"],
    ["lib/skipped.css", "--my-colour", "--my-colour", "lib/skipped.css", "lib/skipped.css"],
    ["lib/core.py", "def lonely", "lonely", "lib/core.py", "lib/user.py"],
  ]) {
    await press("Control+p");
    await page.getByRole("combobox", { name: "Find a file" }).fill(path);
    await press("Enter");
    await page.locator(`.code[aria-label="${path}"] .source`).first().waitFor();
    await moveToName(page, line, name, "head");
    await press("w");
    await page.getByRole("button", { name: `Search all files for ${name}`, exact: true }).click();
    const found = page.locator(".results button");
    await found
      .and(page.locator(`[title^='${last}']`))
      .first()
      .waitFor();
    assert.ok((await found.first().getAttribute("title")).startsWith(first));
    assert.equal(await field.inputValue(), name);
    await field.press("Escape");
    await press("Escape");
  }
  // The search does not read the old side, and says so there.
  const layout = (name) => page.getByRole("button", { name, exact: true }).click();
  await layout("Split");
  await page.locator(".code [data-side=base] .source").first().waitFor();
  await moveToName(page, "def lonely", "lonely", "base");
  await press("w");
  await page.getByRole("button", { name: "Search the new side for lonely", exact: true }).waitFor();
  await press("Escape");
  await layout("Unified");
}

// SCSS is coloured without a grammar, and its custom properties are links all the same.
export async function customProperties(page, review) {
  await page.goto(review.items.at(-2).url);
  await page.locator('.code[aria-label="page.scss"] .source').first().waitFor();
  await point(page, "color: var(--ink);", "--ink");
  await page.keyboard.press("g");
  const definitions = page.locator(".locations.definitionPanel");
  await definitions.filter({ hasText: "--ink: black;" }).filter({ hasText: ".dark" }).waitFor();
  await page.getByRole("button", { name: "Close locations" }).click();
  await point(page, "background: var(--paper);", "--paper");
  await page.locator(".signature .documentation").filter({ hasText: "The page." }).waitFor();
  await page.keyboard.press("g");
  await page.locator('.code[aria-label="tokens.css"] .row.active[data-active=head]').waitFor();
}

// Move the code sideways to x, as a trackpad does over the left pane, or
// over the side that holds the given line.
async function scrollAcross(target, x) {
  await target.evaluate((el, x) => {
    const at = -new DOMMatrix(getComputedStyle(el.querySelector(".ink")).transform).e;
    const clientX = el.getBoundingClientRect().left + 1;
    el.dispatchEvent(
      new WheelEvent("wheel", { deltaX: x - at, clientX, bubbles: true, cancelable: true }),
    );
  }, x);
  await frames(target.page());
}

// Point at the new position before the browser delivers the scroll event.
async function pointBeforeScrollEvent(scroller, [x, y], dy) {
  await scroller.evaluate(
    async (el, [x, y, dy]) => {
      const scrolled = new Promise((resolve) =>
        el.addEventListener("scroll", resolve, { once: true }),
      );
      const top = el.scrollTop;
      el.scrollTop += dy;
      if (el.scrollTop === top) throw Error("Expected to scroll");
      const clientY = y - (el.scrollTop - top);
      document
        .elementFromPoint(x, clientY)
        .dispatchEvent(new PointerEvent("pointermove", { clientX: x, clientY, bubbles: true }));
      await scrolled;
    },
    [x, y, dy],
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
    await pointBeforeScrollEvent(code, [x, y], -offset);
    const compact = () =>
      card.evaluate((el) => (el.isConnected ? el.classList.contains("aboveSource") : null));
    assert.equal(await compact(), true, "the first line needs a compact card");
    await pointBeforeScrollEvent(code, [x, y + offset], offset);
    assert.equal(await compact(), false, "space beside the code is available again");
  } finally {
    await page.setViewportSize(original);
  }
}

// When earlier rows load, the card makes room for the calculation just
// above the name. The distant wrapped comment must not push it off to the
// top of the window. scrollPlacement covers a long line beside the card.
async function latePlacement(page, review, wrap) {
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
    if (wrapped !== wrap) await page.keyboard.press("y");
    const active = page.locator(wrap ? ".code.wrap" : ".code:not(.wrap)");
    // Start at the request boundary so the wheel exposes the same gap
    // before row 200 regardless of how much context the item opened with.
    const top = await active.evaluate((el) => {
      el.scrollTop = el.querySelector("#row-200").offsetTop;
      return el.scrollTop;
    });
    await active.hover();
    await page.mouse.wheel(0, wrap ? -350 : -150);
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
    assert.equal(result.compact, false);
    assert.equal(result.gap, 16);
    if (wrapped !== wrap) await page.keyboard.press("y");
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
    await page.keyboard.press("y");
    await page.locator(".code:not(.wrap)").waitFor();
    const split = await page.locator(".code.split").count();
    if (!split) await page.keyboard.press("s");
    const source = page.locator(".code.split #row-200 [data-side=head] .source");
    await source.waitFor();
    const [taxX] = await point(page, "function fee", "tax");
    const position = await point(page, "function fee", "fee");
    await docs.waitFor();
    // Pointer capture sends the last move to the viewer instead of the source.
    const [x, y] = await point(page, "function fee", "fee");
    await page.mouse.move(x - 2, y);
    await page.mouse.down();
    await page.mouse.move(x - 1, y);
    await page.mouse.up();
    await docs.waitFor();
    // Scrolling sideways changes the name under the stationary pointer.
    await scrollAcross(source, taxX - position[0]);
    await page.locator(".signature").waitFor({ state: "hidden" });
    await page.keyboard.press("Escape"); // Clear fee so the pointer targets tax.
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
  await openAfterPoll(page);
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
    assert.equal(await card.evaluate((el) => el.style.animationName), "none");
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
  const ratio = (a, b) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);

  const root = document.documentElement;
  const original = root.getAttribute("data-theme");
  const readings = [];
  const syntax = [];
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
      const colors = getComputedStyle(root);
      const { backgroundColor: paper } = getComputedStyle(document.querySelector(".canvas"));
      // Text of the window on what it stands on, and code in rendered Markdown.
      if (theme.endsWith("Light"))
        for (const [name, on] of [
          ...["ink", "subtle", "comment", "operator", "number"].map((name) => [name, "panel"]),
          ...["muted", "blue", "green", "red", "amber"].map((name) => [name, "highlight"]),
          ...[
            ["amber", "caution"],
            ["subtle", "raised"],
          ],
        ]) {
          const [ink, fill] = [name, on].map((v) => luminance(colors.getPropertyValue(`--${v}`)));
          syntax.push({ theme, name, on, contrast: ratio(ink, fill) });
        }
      for (const side of ["head", "base"]) {
        const cell = document.querySelector(`.${side}:has(.word)`);
        const line = getComputedStyle(cell).backgroundColor;
        // What the current line starts from, over the paper and over a change.
        const active = getComputedStyle(document.querySelector(".row.active .source"));
        const current = active.getPropertyValue("--current-fill");
        for (const name of [
          ...["ink", "keyword", "operator", "type", "function"],
          ...["property", "string", "comment", "number"],
        ])
          for (const layers of [[line], [line, current], [paper, current]]) {
            const ink = luminance(colors.getPropertyValue(`--${name}`));
            const contrast = ratio(ink, layers.map(luminance).at(-1));
            syntax.push({ theme, side, name, layers, contrast });
          }
        const token = document.querySelector(`.${side} .t-property.word`);
        const word = getComputedStyle(token).backgroundColor;
        // The changed property should read as added or removed even without Find.
        luminance(getComputedStyle(token).color);
        const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
        if (side === "head" ? g <= Math.max(r, b) : r <= Math.max(g, b))
          throw Error(
            `${theme} ${side} changed word has neutral or wrong-side ink: ${r},${g},${b}`,
          );
        for (const highlight of ["", "::highlight(found)", "::highlight(current-match)"]) {
          const style = getComputedStyle(token, highlight);
          luminance(word);
          const background = luminance(style.backgroundColor);
          const ink = luminance(style.color);
          readings.push({ theme, side, highlight, contrast: ratio(ink, background), background });
        }
      }
    }
  } finally {
    if (original === null) root.removeAttribute("data-theme");
    else root.dataset.theme = original;
  }
  // A person's own colour is mixed in as it is.
  root.style.setProperty("--added", "#aabbcc");
  const cell = document.querySelector(".head:has(.word)");
  const own = getComputedStyle(cell).backgroundColor;
  cell.style.background = "color-mix(in srgb, #aabbcc 10%, var(--code-paper))";
  const mixed = getComputedStyle(cell).backgroundColor;
  cell.style.background = "";
  root.style.removeProperty("--added");
  // So is it with a background that the person gave the code view alone.
  const view = document.querySelector(".canvas");
  view.style.setProperty("--code-paper", "#ffffff");
  const onWhite = getComputedStyle(cell).backgroundColor;
  cell.style.background = "color-mix(in srgb, var(--change) 10%, #ffffff)";
  const mixedWhite = getComputedStyle(cell).backgroundColor;
  cell.style.background = "";
  view.style.removeProperty("--code-paper");
  return { readings, syntax, own: [own, onWhite], mixed: [mixed, mixedWhite] };
}

function wholeUses(panel) {
  return panel.locator(".usageResults").evaluate((el) => {
    const box = el.getBoundingClientRect();
    return [...el.querySelectorAll("button")].filter((row) => {
      const r = row.getBoundingClientRect();
      return r.top >= box.top - 1 && r.bottom <= box.bottom + 1;
    }).length;
  });
}

// Check the destination ink and the selected result separately. A logical
// row can be active even when the followed name is hidden by the panel.
export async function visibleDestinations(page, review, phase, window) {
  const client = window ? "desktop" : "browser";
  phase(`${client} list placement`);
  const original = window ? await window.evaluate((w) => w.getContentSize()) : page.viewportSize();
  const resize = (width, height) =>
    window
      ? window.evaluate((w, size) => w.setContentSize(...size), [width, height])
      : page.setViewportSize({ width, height });
  const press = (key) => page.keyboard.press(key);
  const file = page.locator(".code");
  const panel = page.locator(".locations");
  const results = panel.locator(".results");
  const preview = page.locator(".signature.candidateCard");
  const openFile = async (width, height, wrap, path) => {
    await resize(width, height);
    await page.goto(review.items[0].url);
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
    // Keys do nothing in a window without the focus, and Chromium drops those that come
    // before a new page is on screen.
    await page.waitForFunction(
      () =>
        document.hasFocus() && performance.getEntriesByName("first-contentful-paint").length > 0,
    );
    await press("Control+p");
    await page.getByRole("combobox", { name: "Find a file" }).fill(path);
    await page.locator(".finder .option").filter({ hasText: path }).first().click();
    await page.locator(`.code[aria-label="${path}"] .source`).first().waitFor();
    await file.focus();
    const split = page.getByRole("button", { name: "Split", exact: true });
    if ((await split.getAttribute("aria-pressed")) !== "true") await press("s");
    await page.getByRole("button", { name: "Split", exact: true, pressed: true }).waitFor();
    await page.locator(path === "tall.ts" ? ".code:not(.split)" : ".code.split").waitFor();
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
    // The name is marked once the destination file's navigation answers
    // arrive, which can take several frames. Wait for all three at once.
    const check = await results.evaluate(async (list, word) => {
      const end = performance.now() + 5000;
      for (;;) {
        await new Promise((r) => requestAnimationFrame(r));
        const state = measure();
        if (performance.now() > end || (state.marked === word && state.source && state.result))
          return state;
      }
      function measure() {
        const name = CSS.highlights.get("follow")?.values().next().value;
        const ink = name?.getBoundingClientRect();
        const row = list.querySelector(".chosen").getBoundingClientRect();
        const viewport = list.getBoundingClientRect();
        return {
          marked: name?.toString(),
          source:
            !!ink &&
            !!document
              .elementFromPoint(ink.left + ink.width / 2, ink.top + ink.height / 2)
              ?.closest(".code"),
          result:
            row.top >= viewport.top - 1 &&
            row.bottom <= viewport.bottom + 1 &&
            [row.top + 2, row.bottom - 2].every((y) =>
              document.elementFromPoint(row.left + row.width / 2, y)?.closest(".chosen"),
            ),
        };
      }
    }, word);
    assert.deepEqual(check, { marked: word, source: true, result: true }, `line ${line}`);
  }
  const painted = () =>
    page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  // A list is at its name, with an arrow, only while the name shows, and
  // docked otherwise. It stays inside its code pane unless no band of the
  // pane clear of the name and the destination holds its controls and
  // first result (at most three lines of it). Then the pane cuts it off, or
  // docked it extends above by no more than those need. Strictly, it stays
  // inside.
  async function placed(path, line, strict = false) {
    await painted();
    const state = await panel.evaluate(
      (el, { path, line, strict }) => {
        const code = document.querySelector(".code");
        const view = code.getBoundingClientRect();
        const top = view.top;
        const bottom = Math.min(view.top + code.clientHeight, innerHeight);
        const box = el.getBoundingClientRect();
        let name;
        if (code.getAttribute("aria-label") === path)
          for (const source of code.querySelectorAll("[data-side=head] .source")) {
            if (!source.textContent.includes(line)) continue;
            const r = source.getBoundingClientRect();
            if (r.bottom > top && r.top < bottom) name = r;
            break;
          }
        const list = el.querySelector(".results");
        const max = el.style.maxHeight;
        el.style.maxHeight = "none";
        const row = list.querySelector("button");
        const start = list.getBoundingClientRect().top - list.scrollTop;
        const first = row
          ? Math.min(
              row.getBoundingClientRect().bottom - start,
              3 * parseFloat(getComputedStyle(row).lineHeight),
            )
          : 0;
        // The 2 px are the client's allowance for rounding.
        const need = el.offsetHeight - list.clientHeight + first + 2;
        el.style.maxHeight = max;
        const marks = ["follow", "current-match"].flatMap((h) =>
          [...(CSS.highlights.get(h)?.values() ?? [])].map((r) => r.getBoundingClientRect()),
        );
        const avoid = [name, ...marks]
          .filter((r) => r?.height && r.bottom > top && r.top < bottom)
          .sort((a, b) => a.top - b.top);
        // The client keeps the list 6 px from the pane's edges.
        const end = bottom - 6;
        let band = 0;
        let from = top + 6;
        for (const r of [...avoid, { top: bottom, bottom }]) {
          band = Math.max(band, Math.min(r.top - 4, end) - from);
          from = Math.max(from, r.bottom + 4);
        }
        const sides =
          box.left >= view.left - 1 &&
          box.right <= Math.min(view.left + code.clientWidth, innerWidth) + 1 &&
          box.bottom <= bottom + 1;
        return {
          inside:
            (sides && box.top >= top - 1) ||
            (!strict &&
              // The client extends it when that band cuts off the first
              // result by more than a pixel, before rounding.
              band < need &&
              (!!el.dataset.arrow || (sides && box.top >= 0 && box.top >= top - need - 6))),
          arrow: !!name || !el.dataset.arrow,
          docked: !el.dataset.arrow && box.toJSON(),
          above: Math.round(top - box.top),
          need: Math.round(need),
          band: Math.round(band),
        };
      },
      { path, line, strict },
    );
    const { docked, above, need, band, ...rest } = state;
    assert.deepEqual(
      rest,
      { inside: true, arrow: true },
      JSON.stringify({ path, line, docked, above, need, band }),
    );
    return docked;
  }
  // The current Find match and the marked name are not under the list.
  async function clear() {
    await painted();
    await painted();
    const covered = await panel.evaluate((el) => {
      const code = document.querySelector(".code").getBoundingClientRect();
      const out = [];
      for (const name of ["current-match", "follow"])
        for (const range of CSS.highlights.get(name)?.values() ?? []) {
          const r = range.getBoundingClientRect();
          if (!r.width || r.bottom <= code.top || r.top >= code.bottom) continue;
          const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
          if (el.contains(hit)) out.push([name, range.toString(), r.toJSON()]);
        }
      return out;
    });
    assert.deepEqual(covered, []);
  }
  // The file a jump went to shows, with its active row.
  async function landed() {
    await page.waitForFunction(() => {
      const code = document.querySelector(".code");
      return code?.clientHeight > 0 && code.querySelector(".row.active");
    });
    await painted();
  }
  async function visibleMatch(line, word = "countCalls", side = "head") {
    const active = file.locator(`.row.active[data-row="${line - 1}"]`);
    await active.waitFor();
    await painted();
    const name = await nameBox(active, word, word, side);
    assert.ok(
      await file.evaluate(
        (code, { x, top, bottom }) =>
          [top + 1, bottom - 1].every(
            (y) => document.elementFromPoint(x, y)?.closest(".code") === code,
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
    // The bar covers the first lines, because the code stays where it was.
    await file.evaluate((el) => {
      el.scrollTop = 0;
    });
    await uses();
  }
  async function showPick(width, height, block = "center") {
    await resize(width, height);
    await page.goto(review.items[0].url);
    const pick = page.locator("[data-side=head] .source").filter({ hasText: "obj.pick" }).first();
    await pick.waitFor();
    if (await page.locator(".code.split").count()) await press("s");
    await page.locator(".code:not(.split)").waitFor();
    await pick.evaluate((el, block) => el.scrollIntoView({ block, inline: "center" }), block);
    await painted();
  }
  async function previewPick(width, height, block) {
    await showPick(width, height, block);
    await point(page, "obj.pick", "pick");
    await preview.filter({ hasText: "of 7" }).waitFor();
  }
  // An overflowing header can leave the list with a nominal 28px viewport
  // entirely outside the card. Check the actual hit targets before clicking.
  async function usable(line, word) {
    await painted();
    const name = await nameBox(file, line, word, "head");
    const layout = await panel.evaluate((el, name) => {
      const box = el.getBoundingClientRect();
      const list = el.querySelector(".results");
      const view = list.getBoundingClientRect();
      const row = list.querySelector(".chosen") ?? list.querySelector("button");
      function fits(node, bounds) {
        const r = node.getBoundingClientRect();
        return (
          r.left >= bounds.left - 1 &&
          r.right <= bounds.right + 1 &&
          r.top >= bounds.top - 1 &&
          r.bottom <= bounds.bottom + 1 &&
          // Probe the last whole pixel. A fractional hit can also pick up
          // the next file's sticky heading, even when the boxes just touch.
          [r.top + 1, Math.floor(r.bottom) - 1].every((y) =>
            node.contains(document.elementFromPoint(r.left + r.width / 2, y)),
          )
        );
      }
      return {
        panel:
          box.top >= 0 && box.bottom <= innerHeight && box.left >= 0 && box.right <= innerWidth,
        source: [name.top + 1, name.bottom - 1].every((y) =>
          document.elementFromPoint(name.x, y)?.closest(".code"),
        ),
        controls: [...el.querySelectorAll(".locationHeader :is(button, select)")].every((node) =>
          fits(node, box),
        ),
        result: fits(row, view) && fits(row, box),
      };
    }, name);
    assert.deepEqual(layout, { panel: true, source: true, controls: true, result: true });
  }
  // With ample room beside the code, the hover itself should become the
  // interactive list without jumping to another part of the window.
  async function pin(key, { release, rise = false } = {}) {
    const hover = await page.locator(".signature").elementHandle();
    const { x, y } = await hover.boundingBox();
    await press(key);
    release?.resolve();
    await results.locator("button").first().waitFor();
    await painted();
    assert.equal(await page.locator(".locations:visible, .signature:visible").count(), 1);
    assert.ok(await panel.evaluate((el, previous) => el === previous, hover));
    const box = await panel.boundingBox();
    if (key === "w") {
      const bottom = await file.evaluate((el) => el.getBoundingClientRect().top + el.clientHeight);
      assert.equal(y + box.height > bottom, rise, JSON.stringify({ y, box, bottom }));
      assert.ok(box.y + box.height <= bottom);
      assert.equal(await wholeUses(panel), 8);
    }
    if (rise) {
      assert.equal(box.x, x);
      assert.ok(box.y < y);
    } else assert.deepEqual([box.x, box.y], [x, y]);
    const anchor = await panel.evaluate((el) => {
      const box = el.getBoundingClientRect();
      const name = CSS.highlights.get("follow").values().next().value.getBoundingClientRect();
      const range = document.createRange();
      const ends = Array.from(document.querySelectorAll(".code .source"), (source) => {
        range.selectNodeContents(source);
        return range.getBoundingClientRect().right;
      });
      const tip = getComputedStyle(el, "::before");
      const y = box.top + el.clientTop + parseFloat(tip.top) + parseFloat(tip.height) / 2;
      return {
        gap: box.left - Math.max(...ends),
        arrow:
          tip.content !== "none" &&
          tip.display !== "none" &&
          parseFloat(tip.left) < 0 &&
          parseFloat(tip.width) > 0 &&
          y >= name.top &&
          y <= name.bottom,
      };
    });
    assert.ok(anchor.arrow && anchor.gap > 0 && anchor.gap <= 32, JSON.stringify(anchor));
    return box;
  }
  try {
    await openFile(1180, 800, false, "main.ts");
    await pinnedSplit(page);
    await previewPick(1440, 900);
    const paths = await preview.locator(".candidatePath bdi").allTextContents();
    assert.equal(paths.length, 5);
    const rowPositions = (list) =>
      list.locator(".candidateRow").evaluateAll((rows) =>
        rows.slice(0, 5).map((el) => {
          const { x, y, height } = el.getBoundingClientRect();
          return [x, y, height];
        }),
      );
    const shownRows = await rowPositions(preview);
    const pinned = await pin("g");
    assert.deepEqual(await rowPositions(panel), shownRows);
    assert.ok(await results.evaluate((el) => el.scrollWidth === el.clientWidth));
    // Another name gets its own hover without moving the pinned candidates.
    await moveToName(page, "twice(local)", "twice", "head");
    await painted();
    await page.locator(".signature").filter({ hasText: "twice" }).waitFor();
    assert.deepEqual(await panel.boundingBox(), pinned);
    const choices = results.locator("button.candidateRow");
    assert.equal(await choices.count(), 7);
    const files = await choices.locator(".candidatePath bdi").allTextContents();
    assert.deepEqual(files.slice(0, paths.length), paths);
    // The pointer is over the card now. The last name it crossed was
    // twice, but both commands here still refer to pick.
    const sameCard = await panel.elementHandle();
    await choices.nth(2).hover();
    await press("w");
    await panel
      .filter({ hasText: "Where used · pick" })
      .locator(".usageResults button")
      .first()
      .waitFor();
    await press("g");
    await choices.first().waitFor();
    assert.ok(await panel.evaluate((el, previous) => el === previous, sameCard));
    assert.deepEqual(await choices.locator(".candidatePath bdi").allTextContents(), files);
    await choices.nth(2).click();
    await page
      .locator(`.code[aria-label="${paths[2]}"] .row.active`)
      .filter({ hasText: "function pick" })
      .waitFor();
    assert.equal(await results.locator(".chosen .candidatePath bdi").textContent(), paths[2]);
    await press("Escape");
    await panel.waitFor({ state: "hidden" });

    // Keep the panel still as the reader goes from one end of the file to
    // the other and into another file. The selection moves inside the list.
    await openFile(1440, 900, false, "uses.ts");
    await press("s");
    await page.locator(".code:not(.split)").waitFor();
    // The desktop can cap the requested height. Pick one call low enough
    // that the eight uses must move up and one high enough to stay put.
    const pinUses = async (row, rise) => {
      await point(page, "compute(1)", "compute", "head", file.locator(`[data-row="${row}"]`));
      await page.locator(".signature .documentation").waitFor();
      await pin("w", { rise });
    };
    await pinUses(18, true);
    await press("Escape");
    await panel.waitFor({ state: "hidden" });
    await pinUses(3, false);
    const more = panel.getByRole("button", { name: "More uses" });
    await more.waitFor();
    const position = () =>
      panel.evaluate((el) =>
        [el, ...el.querySelectorAll(".locationHeader button[aria-label]")].map((node) =>
          node.getBoundingClientRect().toJSON(),
        ),
      );
    const start = await position();
    await more.click();
    await panel.getByText("69", { exact: true }).waitFor();
    assert.deepEqual(await position(), start);
    // Away from its name the list docks, and stays docked in place from one
    // end of the file to another file.
    await press("Shift+F8");
    await visible(68, "compute");
    const docked = await placed("uses.ts", "compute(1)");
    assert.ok(docked);
    await press("F8");
    await page
      .locator('.code[aria-label="main.ts"] .row.active')
      .filter({ hasText: "math.compute" })
      .waitFor();
    // The other file's banner shortens the pane. The list keeps its corner.
    const corner = ({ right, bottom }) => [Math.round(right), Math.round(bottom)];
    assert.deepEqual(corner(await placed("uses.ts", "compute(1)")), corner(docked));
    await results.locator("button").nth(1).click();
    await visible(1, "compute");
    await placed("uses.ts", "compute(1)");
    await press("Escape");
    await panel.waitFor({ state: "hidden" });

    // A distant use on an unwrapped line can be off the right edge.
    // Keep the compact panel still while revealing the exact occurrence.
    await open(520, 385, false);
    await painted();
    // Without room for the heading and a use, the first use is what shows.
    const first = await results.evaluate(async (list) => {
      list.style.maxHeight = "40px";
      for (let i = 0; i < 2; i++) await new Promise((r) => requestAnimationFrame(r));
      const view = list.getBoundingClientRect();
      const row = list.querySelector("button").getBoundingClientRect();
      list.style.maxHeight = "";
      return view.height < 41 && row.top >= view.top - 1 && row.bottom <= view.bottom + 1;
    });
    assert.ok(first, "the first use is cut off");
    await painted();
    for (let i = 0; i < 16; i++) await press("F8");
    await visible(17);
    await placed("locations.ts", "tally(2)");
    await press("Shift+F8");
    await visible(16);
    await placed("locations.ts", "tally(2)");
    // The list can have another height while a row is chosen, or be hidden, or
    // still be scrolling. For less than a frame that is not reported as a
    // resize, as long as it ends as it was: here with its heading and one row.
    for (const [passing, back] of [
      [{ height: "200px" }],
      [{ height: "10px", frames: 2 }, true],
      [{ height: "56px", display: "none" }],
      [{ height: "56px", scrolled: true }, true],
    ]) {
      await results.evaluate(
        async (list, [{ height, display = "", frames, scrolled }, shiftKey]) => {
          const box = (height, display) =>
            Object.assign(list.style, { minHeight: height, maxHeight: height, display });
          const painted = async (frames) => {
            for (let i = 0; i < frames; i++) await new Promise((r) => requestAnimationFrame(r));
          };
          box("56px", "");
          await painted(2);
          // Between two frames, as a real key arrives.
          await new Promise((r) => setTimeout(r));
          box(height, display);
          const press = { key: "F8", code: "F8", shiftKey, bubbles: true, cancelable: true };
          document.activeElement.dispatchEvent(new KeyboardEvent("keydown", press));
          // Otherwise in one task, before the panel is placed again.
          if (frames) await painted(frames);
          box("56px", "");
          if (scrolled) list.scrollTop = 0;
        },
        [passing, !!back],
      );
      await visible(back ? 16 : 17);
    }
    // A click on a chosen row that was cut off shows the rest of it.
    await results.evaluate((list) => {
      list.scrollTop -= 10;
    });
    await painted();
    await results.locator(".chosen").click({ position: { x: 60, y: 4 } });
    await visible(16);
    await press("Escape");
    // Whatever moves the pane after a destination leaves it clear: the Find
    // bar opening and closing, a resize and the file tree.
    const find = page.getByLabel("Search in the file", { exact: true });
    for (const [width, height] of [
      [520, 385],
      [900, 600],
    ]) {
      await open(width, height, false);
      await press("F8");
      await press("F8");
      await clear();
      await press("Control+f");
      await clear();
      await press("Escape");
      await clear();
      await press("Control+f");
      await find.fill("tally(5)");
      await page.locator(".findBar").getByText("0 / 1", { exact: true }).waitFor();
      await find.press("Enter");
      await page.locator(".findBar").getByText("1 / 1", { exact: true }).waitFor();
      await clear();
      await press("Escape");
      await page.locator(".findBar").waitFor({ state: "hidden" });
      await clear();
      await resize(width + 80, height + 40);
      await page.waitForFunction((w) => innerWidth === w, width + 80);
      await clear();
      await file.focus();
      // [ shows and hides the left panel.
      await press("[");
      await clear();
      await press("[");
      await clear();
      await placed("locations.ts", "tally(2)");
      await press("Escape");
    }
    // At ordinary sizes both lists stay inside the pane through jumps and Find.
    for (const [width, height] of [
      [700, 500],
      [900, 600],
      [1280, 800],
    ])
      for (const split of [true, false])
        for (const [path, line, word, key] of [
          ["locations.ts", "tally(2)", "tally", "w"],
          ["main.ts", "obj.pick", "pick", "g"],
        ]) {
          await openFile(width, height, false, path);
          if (!split) {
            await press("s");
            await page.locator(".code:not(.split)").waitFor();
          }
          await point(page, line, word);
          await press(key);
          await results.locator("button").first().waitFor();
          await placed(path, line, true);
          for (let i = 0; i < 2; i++) {
            await press("F8");
            await landed();
            await placed(path, line, true);
          }
          await press("Control+f");
          await placed(path, line, true);
          await press("Escape");
          await placed(path, line, true);
          await file.focus();
          await press("Escape");
          await panel.waitFor({ state: "hidden" });
        }
    // While a jump's file has no size yet, the list doesn't point at the
    // name it left. Once the file shows, it is placed there.
    const held = Promise.withResolvers();
    const hold = async (route) => {
      if (route.request().postDataJSON().path === "main.ts") return route.continue();
      await held.promise;
      // A later request can replace one held here.
      await route.continue().catch(() => {});
    };
    await openFile(900, 600, false, "main.ts");
    await point(page, "obj.pick", "pick");
    await press("g");
    await results.locator("button").first().waitFor();
    await page.route("**/owner/file_rows", hold);
    try {
      await routesApply(page);
      await press("F8");
      await page.waitForFunction(() => !document.querySelector(".code")?.clientHeight);
      await painted();
      assert.ok(
        await panel.evaluate((el) => !el.checkVisibility() || !el.dataset.arrow),
        "the list pointed at a name no longer shown",
      );
    } finally {
      held.resolve();
      await page.unroute("**/owner/file_rows", hold);
    }
    await landed();
    await placed("main.ts", "obj.pick", true);
    await press("Escape");

    phase(`${client} compact lists`);
    // Layout changes restore the hover too. Keep the last F8 destination clear.
    for (const key of ["s", "y"]) {
      await openFile(520, 385, false, "locations.ts");
      await point(page, "tally(6)", "tally");
      await press("w");
      await results.locator("button").first().waitFor();
      for (let i = 0; i < 4; i++) {
        await press("F8");
        await landed();
      }
      await visible(5);
      await point(page, "tally(7)", "tally");
      await page.mouse.wheel(0, 40);
      await painted();
      await painted();
      await press(key);
      await page
        .locator(key === "s" ? ".code:not(.split) .source" : ".code.wrap .source")
        .first()
        .waitFor();
      await painted();
      const name = await nameBox(file, "tally(4)", "tally", "head");
      const box = await panel.boundingBox();
      assert.ok(
        box &&
          (box.y >= name.bottom ||
            box.y + box.height <= name.top ||
            box.x > name.x ||
            box.x + box.width < name.x),
        `the list covered line 5 after ${key}`,
      );
      await press("Escape");
    }
    await openFile(1280, 900, false, "locations.ts");
    await sideways(page);
    await openFile(1280, 400, false, "locations.ts");
    await scrollBars(page);
    await autoscroll(page);
    await openFile(1280, 400, false, "wide.ts");
    await wideLines(page);
    // Opened in a short pane, the list stays inside it.
    await open(520, 300, false);
    await placed("locations.ts", "tally(2)");
    await press("Escape");
    await openFile(520, 300, false, "locations.ts");
    await press("s");
    await page.locator(".code:not(.split)").waitFor();
    await point(page, "tally(2)", "tally");
    await press("w");
    await results.locator("button").first().waitFor();
    await placed("locations.ts", "tally(2)");
    await press("Escape");

    // The hover can fit only part of the list here. Keep each declaration
    // and its path together, and leave the pointed name unobstructed.
    // It opens beside the name in the wide window, and over it in the other.
    for (const [width, height] of [
      [1000, 340],
      [500, 380],
    ]) {
      await previewPick(width, height);
      const shown = await preview.evaluate((el) => {
        const box = el.getBoundingClientRect();
        const name = CSS.highlights.get("follow").values().next().value.getBoundingClientRect();
        const frame = el.querySelector(".candidateRows").getBoundingClientRect();
        const rows = Array.from(el.querySelectorAll(".candidateRow")).filter(
          (row) => row.offsetHeight,
        );
        return {
          count: rows.length,
          fits:
            box.top >= 0 &&
            box.bottom <= innerHeight &&
            (box.bottom <= name.top || box.top >= name.bottom || box.left > name.right) &&
            rows.every((row) => row.getBoundingClientRect().bottom <= frame.bottom),
        };
      });
      assert.ok(shown.count > 0 && shown.count < 5 && shown.fits, JSON.stringify(shown));
      assert.ok((await preview.textContent()).includes(`Showing ${shown.count} of 7`));
    }
    const compactCard = await preview.elementHandle();
    await press("g");
    await choices.first().waitFor();
    assert.equal(await choices.count(), 7);
    assert.ok(await panel.evaluate((el, previous) => el === previous, compactCard));
    // The card was over the toolbar. The list stays inside the code.
    await placed("main.ts", "obj.pick");
    assert.ok(
      await results.evaluate(
        (el) =>
          el.firstElementChild.getBoundingClientRect().bottom <= el.getBoundingClientRect().bottom,
      ),
      "the first definition and its path fit together",
    );

    for (const [width, height, block] of [
      [360, 300, "end"],
      [420, 320, "center"],
    ]) {
      await previewPick(width, height, block);
      const hover = await preview.elementHandle();
      for (const key of ["g", "w", "g"]) {
        await press(key);
        await results
          .locator(key === "g" ? ".candidateRow" : ".usageGroup button")
          .first()
          .waitFor();
        assert.ok(await panel.evaluate((node, card) => node === card, hover));
      }
      const beforeClick = await position();
      // A wider UI font can leave too little room for "7 matches".
      // Only the count may shrink when the footer runs out of space.
      const count = panel.locator(".locationCount");
      await count.evaluate((el) => {
        el.style.letterSpacing = "0.25rem";
      });
      assert.deepEqual(await position(), beforeClick);
      await count.evaluate((el) => {
        el.style.letterSpacing = "";
      });
      await choices.first().click();
      await file.locator(".row.active").filter({ hasText: "function pick" }).waitFor();
      await usable("function pick", "pick");
      await placed("main.ts", "obj.pick");
      await press("Escape");
      await panel.waitFor({ state: "hidden" });

      // The first jump adds a banner. Reopen with both More uses and
      // Earlier lists present, with less room on either side of the name.
      await showPick(width, height);
      for (const selected of [false, true]) {
        await file
          .locator("[data-side=head] .source")
          .filter({ hasText: "math.compute" })
          .first()
          .evaluate((el) => el.scrollIntoView({ block: "center", inline: "center" }));
        await painted();
        const name = await point(page, "math.compute", "compute");
        // A selection opens the list without a preview to inherit.
        if (selected) {
          await page.mouse.dblclick(...name);
          await page.locator(".signature").waitFor({ state: "hidden" });
        }
        await press("w");
        await more.waitFor();
        await panel.getByText("64+", { exact: true }).waitFor();
        await press("F8");
        await results.locator(".chosen").waitFor();
        await page.locator(".banner").filter({ hasText: "Possible uses" }).waitFor();
        await usable("math.compute", "compute");
        await placed("main.ts", "math.compute");
        await press("Shift+F8");
        await visible(63, "compute");
        await placed("main.ts", "math.compute");
        await press("F8");
        await file.locator(".row.active").filter({ hasText: "math.compute" }).waitFor();
        await usable("math.compute", "compute");
        await placed("main.ts", "math.compute");
        await panel.getByRole("button", { name: "Close locations" }).click();
      }
    }

    phase(`${client} destinations`);
    await openFile(1280, 840, false, "contrast.ts");
    for (const [side, name] of [
      ["base", "itemPrice"],
      ["head", "unitPrice"],
    ]) {
      assert.deepEqual(await file.locator(`.${side} .word`).allTextContents(), [name, name]);
    }
    await press("Control+f");
    const price = page.getByLabel("Search in the file", { exact: true });
    await price.fill("Price");
    await page.waitForFunction(() => CSS.highlights.get("found")?.size >= 2);
    await price.press("Enter");
    await page.waitForFunction(() => CSS.highlights.get("current-match")?.size === 1);
    const { readings: colors, syntax, own, mixed } = await page.evaluate(wordContrast);
    assert.deepEqual(own, mixed);
    for (const sample of [...syntax, ...colors])
      assert.ok(sample.contrast >= 4.5, JSON.stringify(sample));
    // Each side retains separate changed-word, Find and current-match backgrounds.
    for (let i = 0; i < colors.length; i += 3) {
      assert.equal(new Set(colors.slice(i, i + 3).map((c) => c.background)).size, 3);
    }
    await press("Escape");

    // Put a draft directly beneath the first hit, accounting for the file
    // heading and the Earlier lists control on each subsequent opening.
    await openFile(520, 385, false, "counts.ts");
    await uses();
    await press("Escape");
    await uses();
    await painted();
    const beneath = await results
      .locator("button")
      .first()
      .evaluate((hit) => {
        const rect = hit.getBoundingClientRect();
        const y = rect.top + rect.height / 2;
        return Array.from(document.querySelectorAll(".code .row")).find((row) => {
          const box = row.getBoundingClientRect();
          return box.top <= y && y < box.bottom;
        })?.dataset.row;
      });
    assert.ok(beneath, "first result is outside the code");
    await press("Escape");
    await press("Escape"); // Clear countCalls before targeting the row underneath.
    await file.locator(`[data-row="${beneath}"] [data-side=head] .source`).hover();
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
      // The marker can reach past the list's border, where the wheel scrolls the code.
      const x = (Math.max(box.left, row.left) + Math.min(box.right, row.right)) / 2;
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
    await page.getByLabel("Search in all files", { exact: true }).fill("countCalls");
    await results.locator("button").first().waitFor();
    await press("Enter");
    await results.locator(".chosen").waitFor();
    await visibleMatch(1);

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
          // The cursor can go under a list, which stays at its name.
          else if (key === "Shift+ArrowDown") await landed();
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
    await moveToName(page, "tally(16)", "args", "head");
    assert.equal(await page.evaluate(() => CSS.highlights.has("follow")), false);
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
    let heldPath = "main.ts";
    let release = Promise.withResolvers();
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
      // Pin a resolving signature, then let the real file lookup deliver
      // seven definitions. The card can grow from its opening edge.
      await showPick(1440, 900);
      await moveToName(page, "obj.pick", "pick", "head");
      await page.locator(".signature").filter({ hasText: "Resolving" }).waitFor();
      await pin("g", { release });
      assert.equal(await choices.count(), 7);
      await usable("obj.pick", "pick");
      await press("Shift+F8");
      await file.locator(".row.active").filter({ hasText: "function pick" }).waitFor();
      await usable("function pick", "pick");
      await placed("main.ts", "obj.pick");

      heldPath = "locations.ts";
      release = Promise.withResolvers();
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
    await painted();
    const whole = await nameBox(file, "tally(5)", "tally", "head");
    assert.ok(
      await page.evaluate(
        ({ x, top, bottom }) =>
          [top + 1, bottom - 1].every((y) =>
            document.elementFromPoint(x, y)?.closest(".code .source"),
          ),
        whole,
      ),
      "the list clipped the pointed name",
    );
  } finally {
    await resize(...(window ? original : [original.width, original.height]));
  }
}

export const frames = (page) =>
  page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));

// A list opened from a name sits beside it with one arrow at the name,
// leaves the name readable and moves with it as the code scrolls.
export async function atTheName(page, panel) {
  const geometry = () =>
    panel.evaluate((el) => {
      const highlight = (key) => CSS.highlights.get(key)?.values().next().value;
      const name = (highlight("follow") ?? highlight("selection")).getBoundingClientRect();
      const box = el.getBoundingClientRect();
      const tip = getComputedStyle(el, "::before");
      const side = el.dataset.arrow;
      const at =
        side === "left"
          ? box.top + el.clientTop + parseFloat(tip.top) + parseFloat(tip.height) / 2
          : box.left + el.clientLeft + parseFloat(tip.left) + parseFloat(tip.width) / 2;
      return {
        side,
        top: box.top,
        name: name.top,
        arrow:
          tip.content !== "none" &&
          (side === "left"
            ? at >= name.top && at <= name.bottom && box.left > name.right
            : at >= name.left && at <= name.right),
        clear:
          box.right < name.left ||
          box.left > name.right ||
          box.bottom < name.top ||
          box.top > name.bottom,
      };
    });
  const paint = () =>
    page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  await paint();
  const opened = await geometry();
  assert.ok(opened.arrow && opened.clear, JSON.stringify(opened));
  const moved = await page.locator(".code").evaluate((code) => {
    const from = code.scrollTop;
    code.scrollTop += 40;
    return code.scrollTop - from;
  });
  await paint();
  const scrolled = await geometry();
  assert.ok(Math.abs(scrolled.name - opened.name + moved) <= 1, JSON.stringify(scrolled));
  assert.ok(Math.abs(scrolled.top - scrolled.name - (opened.top - opened.name)) <= 1);
  assert.ok(scrolled.arrow && scrolled.clear, JSON.stringify(scrolled));
  return opened.side;
}

// g and v over a row act on that row: v shows it in Peek, in place of any
// earlier Peek, and g opens it in the reader.
export async function rowKeys(page, row, peek, opened) {
  await row.hover();
  await page.keyboard.press("v");
  await page.locator(".peek").filter({ hasText: peek }).waitFor();
  assert.equal(await page.locator(".peek").count(), 1);
  // Leave the row so Escape closes Peek and keeps the list for g.
  await page.mouse.move(8, 8);
  await page.keyboard.press("Escape");
  await page.locator(".peek").waitFor({ state: "hidden" });
  await row.hover();
  await page.keyboard.press("g");
  await opened.waitFor();
  assert.equal(await page.locator(".peek").count(), 0);
}

// Moving the split changes the name's position without resizing the code area.
async function pinnedSplit(page) {
  const edge = page.getByRole("separator", { name: "Left diff width" });
  const panel = page.locator(".locations");
  await point(page, "obj.pick", "pick");
  await page.keyboard.press("g");
  await panel.locator("button.candidateRow").first().waitFor();
  async function aligned() {
    await frames(page);
    const name = await nameBox(page.locator(".code"), "obj.pick", "pick", "head");
    const tip = await panel.evaluate((el) => {
      if (!["up", "down"].includes(el.dataset.arrow)) return null;
      return el.getBoundingClientRect().left + parseFloat(el.style.getPropertyValue("--tip"));
    });
    assert.ok(tip >= name.left && tip <= name.right, JSON.stringify({ tip, name }));
    return name.x;
  }
  const start = await aligned();
  const box = await edge.boundingBox();
  const x = box.x + box.width / 2;
  const y = box.y + box.height - 55;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x - 104, y, { steps: 8 });
  await aligned();
  await page.mouse.up();
  const moved = await aligned();
  assert.ok(moved < start - 90);
  await edge.press("ArrowRight");
  assert.ok((await aligned()) > moved);
  // A reload before the reset is saved would keep the narrow side.
  const saved = page.waitForResponse((r) => {
    if (!r.url().endsWith("/owner/change_settings")) return false;
    const [change] = r.request().postDataJSON().changes;
    return change.key === "viewer.split_width" && change.value === undefined;
  });
  await edge.dblclick();
  await saved;
  const reset = await aligned();
  assert.ok(Math.abs(reset - start) < 1, `the name is at ${reset} after the reset, not ${start}`);
  await page.keyboard.press("Escape");
}

// Keep the name in view while moving it past both edges of the original card.
async function sideways(page) {
  const file = page.locator(".code");
  const line = "tally(36)";
  const hover = page.locator(".signature");
  for (const side of ["unified", "head", "base"]) {
    const split = side !== "unified";
    const column = split ? side : "head";
    if ((await file.evaluate((el) => el.classList.contains("split"))) !== split)
      await page.keyboard.press("s");
    await page.locator(split ? ".code.split" : ".code:not(.split)").waitFor();
    await file.evaluate((el) => {
      el.scrollTop = el.scrollHeight;
    });
    const source = file.locator(`[data-side=${column}] .source`).filter({ hasText: line }).first();
    await source.evaluate((el) => el.scrollIntoView({ block: "center" }));
    const scroll = (x) => scrollAcross(source, x);
    const name = () => nameBox(file, line, "tally", column);
    await scroll(0);
    const view = await source.boundingBox();
    const original = await name();
    const start = split ? original.x - view.x - view.width + 60 : 0;
    const end = original.x - view.x - 60;
    const aimed = async (card) => {
      const ink = await name();
      const arrow = await card.evaluate((el) => {
        const box = el.getBoundingClientRect();
        const tip = getComputedStyle(el, "::before");
        const side = el.dataset.arrow;
        const x = box.left + el.clientLeft + parseFloat(tip.left) + parseFloat(tip.width) / 2;
        // Probe the arrow outside the card, independent of font rounding.
        const y = side === "up" ? box.top - 3 : box.bottom + 3;
        return { side, x, blocks: el.contains(document.elementFromPoint(x, y)) };
      });
      assert.match(arrow.side, /^(up|down)$/);
      assert.equal(arrow.blocks, false, "the arrow intercepted a click outside the card");
      assert.ok(
        arrow.x >= Math.max(ink.left, view.x) &&
          arrow.x <= Math.min(ink.right, view.x + view.width),
        JSON.stringify({ side, arrow, ink }),
      );
    };
    await scroll(start);
    await point(page, line, "tally", column);
    await aimed(hover);
    await page.mouse.move(10, 10);
    await fixedAcross(page, source, scroll, name, column, [start, end], aimed);
    // A sliver at the outer edge is narrower than the arrow's corner inset.
    if (split) await scroll(original.left - view.x - view.width + 7);
    const near = await name();
    if (side === "base") {
      assert.ok(
        await source.evaluate(
          (el, y) => {
            const x = el.getBoundingClientRect().right - 1;
            return el.contains(document.elementFromPoint(x, y));
          },
          (near.top + near.bottom) / 2,
        ),
        "the split divider covered the last pixel of source",
      );
    }
    if (split) {
      await page.mouse.move(view.x + view.width - 4, (near.top + near.bottom) / 2);
      assert.equal(await hover.getAttribute("data-arrow"), "");
      await page.mouse.move(10, 10);
    }
    // At the inner edge the gutter leaves room to point at the visible letters.
    await scroll(original.right - view.x - 10);
    const ink = await name();
    await page.mouse.move(view.x + 5, (ink.top + ink.bottom) / 2);
    await aimed(hover);
    await page.mouse.move(10, 10);
    await scroll(end);
    await point(page, line, "tally", column);
    await aimed(hover);
    await page.mouse.move(10, 10);
  }
}

// The widest line sets the range before its row is mounted. A bar moves its
// own side alone, and a match off to the right is brought into view.
async function scrollBars(page) {
  const file = page.locator(".code");
  const bars = page.locator(".panBars .panBar");
  const thumb = () => bars.last().locator(".panThumb").boundingBox();
  const scroll = (row) =>
    file.evaluate((el, row) => {
      el.scrollTop = row * parseFloat(getComputedStyle(el).lineHeight);
    }, row);
  const source = (text) =>
    file.locator("[data-side=head] .source").filter({ hasText: text }).first();
  for (const view of ["Split", "Unified", "New only"]) {
    await page.getByRole("button", { name: view, exact: true }).click();
    await page.locator(view === "Split" ? ".code.split" : ".code:not(.split)").waitFor();
    await scroll(0);
    await frames(page);
    assert.equal(await bars.count(), view === "Split" ? 2 : 1);
    assert.equal(await source("tally(36)").count(), 0);
    const before = await thumb();
    await scroll(30);
    await source("tally(36)").waitFor();
    await frames(page);
    assert.deepEqual(await thumb(), before, `the bar jumped in ${view}`);
    const y = before.y + before.height / 2;
    await page.mouse.move(before.x + before.width / 2, y);
    await page.mouse.down();
    await page.mouse.move(2000, y, { steps: 3 });
    await page.mouse.up();
    await frames(page);
    const room = await source("tally(36)").evaluate((el) => {
      const right = el.querySelector(".ink").getBoundingClientRect().right;
      return el.getBoundingClientRect().right - right;
    });
    assert.ok(room >= 0 && room < 16, `the widest line ends ${room} px from the edge in ${view}`);
    if (view === "Split")
      assert.equal(await file.locator("[data-side=base] .ink[style*=transform]").count(), 0);
    await page.keyboard.press("Control+f");
    const find = page.getByLabel("Search in the file", { exact: true });
    for (const text of ["tally(2)", "tally(16)"]) {
      await find.fill(text);
      await page.locator(".findBar").getByText("0 / 1", { exact: true }).waitFor();
      await find.press("Enter");
      await page.locator(".findBar").getByText("1 / 1", { exact: true }).waitFor();
      await frames(page);
      const name = await nameBox(file, text, "tally", "head");
      const pane = await source(text).boundingBox();
      assert.ok(
        name.left >= pane.x && name.right <= pane.x + pane.width,
        JSON.stringify({ view, text, name, pane }),
      );
    }
    await find.press("Escape");
  }
  // A layout with one pane gives each side back its own offset, unless it was
  // moved. Without a bar there is more room at the end of the file, but turning
  // wrapping off again leads back to the same place.
  const layout = async (view) => {
    await page.getByRole("button", { name: view, exact: true }).click();
    await page.locator(view === "Split" ? ".code.split" : ".code:not(.split)").waitFor();
    await frames(page);
  };
  const offsets = () => bars.evaluateAll((all) => all.map((bar) => Number(bar.ariaValueNow)));
  await layout("Split");
  await scrollAcross(source("tally(2)"), 0);
  await scrollAcross(file.locator("[data-side=base] .source").first(), 0);
  await scrollAcross(source("tally(2)"), 135);
  assert.deepEqual(await offsets(), [0, 135]);
  await layout("Unified");
  assert.deepEqual(await offsets(), [135]);
  await layout("Split");
  assert.deepEqual(await offsets(), [0, 135]);
  await scroll(1e4);
  await frames(page);
  const end = await file.evaluate((el) => el.scrollTop);
  for (const wrap of [".wrap", ":not(.wrap)"]) {
    await page.keyboard.press("y");
    await page.locator(`.code${wrap} .row`).first().waitFor();
    await frames(page);
  }
  assert.equal(await file.evaluate((el) => el.scrollTop), end);
}

// The offset and range of a pane, for keys, comments, Peek and changing widths.
export async function wideLines(page) {
  const file = page.locator(".code");
  const press = (key) => page.keyboard.press(key);
  const bars = page.locator(".panBars").getByRole("scrollbar", { includeHidden: true });
  const offset = async (bar = bars.last()) => Number(await bar.getAttribute("aria-valuenow"));
  const source = (text, side = "head") =>
    file.locator(`[data-side=${side}] .source`).filter({ hasText: text }).first();
  const scroll = (x, side) => scrollAcross(source("nnn", side), x);
  const inside = async (name, pane, what) => {
    const box = await pane.boundingBox();
    assert.ok(
      name.left >= box.x && name.right <= box.x + box.width,
      JSON.stringify({ what, name, box }),
    );
  };
  // The widest line is at its end and the padding after it.
  const ended = async (what) => {
    const room = await source("www").evaluate((el) => {
      const right = el.querySelector(".ink").getBoundingClientRect().right;
      const padding = parseFloat(getComputedStyle(el).paddingRight);
      return el.getBoundingClientRect().right - right - padding;
    });
    assert.ok(room > -1 && room < 16, `${what}: the widest line ends ${room} px from the edge`);
  };

  // Keys alone, from the long name at the start of the file.
  await press("ArrowRight");
  await frames(page);
  assert.equal(await offset(), 40, "Right did not scroll the pane");
  await press("ArrowLeft");
  await frames(page);
  assert.equal(await offset(), 0);

  // A pane that is briefly wider returns to its place.
  await scroll(1e6, "base");
  const place = await offset(bars.first());
  const handle = await page.getByRole("separator", { name: "Left diff width" }).boundingBox();
  const x = handle.x + handle.width / 2;
  await page.mouse.move(x, handle.y + 100);
  await page.mouse.down();
  await page.mouse.move(x + 150, handle.y + 100, { steps: 3 });
  await frames(page);
  assert.ok((await offset(bars.first())) < place, "the wider pane kept its offset");
  await press("Escape");
  await page.mouse.up();
  await frames(page);
  assert.equal(await offset(bars.first()), place, "cancelling the resize lost the offset");

  // The marker of a comment shows the text the comment is about.
  const far = () => nameBox(file, "far(2)", "far", "head");
  await scroll(600);
  const word = await far();
  await page.mouse.dblclick(word.x, (word.top + word.bottom) / 2);
  await press("c");
  const field = page.locator(".blurb textarea");
  await field.fill("About this call");
  await field.press("Escape");
  await scroll(0);
  await page.locator(".threadMarks .marker.draft").click();
  await field.waitFor();
  await frames(page);
  await inside(await far(), source("far(2)"), "comment");
  await field.fill("");
  await field.press("Escape");
  await page.locator(".threadMarks .marker.draft").waitFor({ state: "detached" });

  // Peek starts at the name, and its arrow keys stay in it.
  await point(page, "far(2)", "far");
  await press("v");
  const excerpt = page.locator(".peek .excerpt");
  await excerpt.waitFor();
  const name = await excerpt.locator(".definition code").evaluate((el) => {
    const range = document.createRange();
    const text = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    while (text.nextNode() && !text.currentNode.data.includes("far"));
    const at = text.currentNode.data.indexOf("far");
    range.setStart(text.currentNode, at);
    range.setEnd(text.currentNode, at + 3);
    const { left, right } = range.getBoundingClientRect();
    return { left, right };
  });
  await inside(name, excerpt, "Peek");
  const shown = await excerpt.evaluate((el) => {
    el.tabIndex = -1;
    el.focus();
    return el.scrollLeft;
  });
  const reader = await offset();
  await press("ArrowLeft");
  await page.waitForFunction((x) => document.querySelector(".peek .excerpt").scrollLeft < x, shown);
  assert.equal(await offset(), reader, "Left in Peek moved the reader");
  await press("Escape");

  // A count of removed lines further down does not change the range.
  await page.getByRole("button", { name: "New only", exact: true }).click();
  await page.locator(".code:not(.split) .source").first().waitFor();
  await scroll(1e6);
  await ended("the first line");
  const range = () => bars.getAttribute("aria-valuemax");
  const before = await range();
  const count = file.locator(".removed");
  assert.equal(await count.count(), 0);
  await file.evaluate((el) => {
    el.scrollTop = el.scrollHeight;
  });
  await count.waitFor();
  await frames(page);
  assert.equal(await range(), before, "removed lines changed the range");
  await ended("removed lines");
  const room = await count.evaluate(
    (el) => el.closest(".sign").getBoundingClientRect().right - el.getBoundingClientRect().right,
  );
  assert.ok(room >= 0, `the count reaches ${-room} px over the code`);

  // The bundled fonts are equally wide, but the system's need not be. A pane
  // at its right end stays there.
  await page.evaluate(async () => {
    const face = [...document.styleSheets]
      .flatMap((sheet) => [...sheet.cssRules])
      .find((rule) => rule instanceof CSSFontFaceRule && /Commit Mono/.test(rule.cssText));
    const sheet = new CSSStyleSheet();
    const src = face.style.getPropertyValue("src");
    sheet.insertRule(`@font-face { font-family: Wider; size-adjust: 110%; src: ${src}; }`);
    document.adoptedStyleSheets.push(sheet);
    await document.fonts.load("13px Wider");
    document.documentElement.style.setProperty("--code-font", "Wider");
    document.dispatchEvent(new Event("rvw-font"));
  });
  await frames(page);
  await ended("a wider font");
}

// An open list moves sideways with its own side of the code, in the same
// frame, and leaves under the line numbers.
async function fixedAcross(page, source, scroll, name, side, [start, end], aimed) {
  const panel = page.locator(".usagePanel");
  await page.keyboard.press("w");
  await panel.locator(".results button").first().waitFor();
  await page.mouse.move(10, 10);
  await frames(page);
  const read = async () => {
    const { x, y, width, height } = await panel.boundingBox();
    const at = await name();
    return { by: [x - at.left, y - at.top], size: [width, height] };
  };
  const from = await read();
  const { x, width } = await source.boundingBox();
  const opened = await panel.boundingBox();
  // Where nothing but its last pixels under the line numbers is left.
  const under = start + opened.x + opened.width - x + 10;
  const code = page.locator(".code");
  const steps = [end, end + 60 + width / 2, under, end, start, start - width / 2, 0, start];
  const focused = (at) => at.evaluate((el) => el.contains(document.activeElement));
  let last = false;
  for (const to of steps) {
    await scroll(to);
    const now = await read();
    assert.ok(
      [...now.by, ...now.size].every((v, i) => Math.abs(v - [...from.by, ...from.size][i]) <= 1),
      JSON.stringify({ side, to, from, now }),
    );
    const { y, height } = await panel.boundingBox();
    const over = (x) =>
      panel.evaluate(
        (el, [x, y]) => el.contains(document.elementFromPoint(x, y)),
        [x, y + height / 2],
      );
    assert.ok(to <= start || !(await over(x - 4)), `the list covers the line numbers at ${to}`);
    // Neither the pane beside it nor the keyboard reaches the rest of it.
    assert.ok(!(await over(x + width + 12)), `the list left the ${side} pane at ${to}`);
    const box = await panel.boundingBox();
    // To the browser a list that only touches the edge is still in the pane.
    const out = box.x > x + width + 0.01 || box.x + box.width < x - 0.01;
    await page.waitForFunction((out) => document.querySelector(".usagePanel").inert === out, out);
    if (last && out) assert.ok(await focused(code), "the list took the focus out of view");
    await code.focus();
    await page.keyboard.press("Tab");
    last = await focused(panel);
    assert.equal(last, !out);
    await panel.evaluate((el) => el.scrollIntoView({ block: "nearest", inline: "center" }));
    assert.equal(await code.evaluate((el) => el.scrollLeft), 0, `the ${side} list moved the code`);
  }
  await code.focus();
  // Both have moved before the next frame is drawn.
  const moved = await source.evaluate((el) => {
    const ink = el.querySelector(".ink");
    const list = document.querySelector(".usagePanel");
    const left = () => [ink, list].map((at) => at.getBoundingClientRect().left);
    const before = left();
    const clientX = el.getBoundingClientRect().left + 1;
    el.dispatchEvent(new WheelEvent("wheel", { deltaX: 30, clientX, bubbles: true }));
    return left().map((x, i) => Math.round(before[i] - x));
  });
  assert.deepEqual(moved, [30, 30], side);
  const other = page.locator(
    `.code.split [data-side=${side === "head" ? "base" : "head"}] .source`,
  );
  if (await other.count()) {
    const { x } = await panel.boundingBox();
    await scrollAcross(other.first(), 200);
    assert.equal((await panel.boundingBox()).x, x, `the other side moved the ${side} list`);
    await scrollAcross(other.first(), 0);
  }
  // A new place starts from where the code is now.
  await scroll(end);
  await page.evaluate(() => document.dispatchEvent(new Event("rvw-font")));
  await frames(page);
  await aimed(panel);
  await page.keyboard.press("Escape");
}

// Middle click scrolls whatever is under it until the next click or key.
export async function autoscroll(page) {
  const file = page.locator(".code");
  const mark = page.locator(".autoscroll");
  const middle = { button: "middle" };
  const place = (pane) =>
    pane.evaluate((el) => {
      const ink = el.matches(".code") && el.querySelector("[data-side=head] .ink");
      const x = ink ? -new DOMMatrix(getComputedStyle(ink).transform).e : el.scrollLeft;
      return { x, y: el.scrollTop };
    });
  // Start in a pane, clear of the divider between its sides, then move the
  // pointer this far away.
  const inside = async (pane) => {
    const box = await pane.boundingBox();
    return [box.x + box.width * 0.7, box.y + box.height / 2];
  };
  const start = async (pane, dx, dy) => {
    const [x, y] = await inside(pane);
    await page.mouse.click(x, y, middle);
    await mark.waitFor();
    await page.mouse.move(x + dx, y + dy);
  };
  const moving = async (pane, axis) => {
    const from = await place(pane);
    for (let i = 0; i < 50; i++) {
      await frames(page);
      if (Math.abs((await place(pane))[axis] - from[axis]) > 2) return;
    }
    assert.fail(`the pane did not scroll along ${axis}`);
  };
  const ended = async (pane, what) => {
    assert.equal(await mark.count(), 0, `${what} did not end it`);
    await frames(page);
    const from = await place(pane);
    await frames(page);
    assert.deepEqual(await place(pane), from, `${what} left it scrolling`);
  };

  // Farther is faster, and the display's frame rate makes no difference.
  // Run the frames by hand, with the times that a display would give them.
  const travel = async (top, ...moves) => {
    await file.evaluate((el, top) => {
      el.scrollTop = top;
    }, top);
    await start(file, 0, 0);
    const result = await file.evaluate(async (el, moves) => {
      const real = window.requestAnimationFrame;
      let queue = [];
      window.requestAnimationFrame = (run) => queue.push(run);
      const run = (time) => {
        const due = queue;
        queue = [];
        for (const run of due) run(time);
      };
      await new Promise((done) => real(done));
      let now = performance.now();
      const box = document.querySelector(".autoscroll").getBoundingClientRect();
      const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
      run(now);
      const from = el.scrollTop;
      for (const [dy, step, count] of moves) {
        const to = { clientX: x, clientY: y + dy };
        window.dispatchEvent(new PointerEvent("pointermove", to));
        for (let i = 0; i < count; i++) {
          now += step;
          run(now);
        }
      }
      const px = el.scrollTop - from;
      const pane = el.getBoundingClientRect();
      const row = document.elementFromPoint(x, pane.bottom - 30)?.closest(".row");
      window.requestAnimationFrame = real;
      run(now);
      return { px, drawn: !!row };
    }, moves);
    await page.mouse.down();
    await page.mouse.up();
    await ended(file, "a click");
    assert.ok(result.drawn, `no rows after ${result.px} px`);
    return result.px;
  };
  const near = await travel(0, [50, 16, 10]);
  const far = await travel(0, [130, 16, 10]);
  // A person sets the speed, and 0 turns it off.
  const speed = async (value) => {
    const read = page.waitForResponse(
      (r) =>
        r.url().endsWith("/owner/find_settings") &&
        r.request().postDataJSON().keys?.includes("viewer.autoscroll"),
    );
    await page.evaluate(async (value) => {
      const { owner } = await import("/session.js");
      const answer = await owner("change_settings", {
        changes: [{ key: "viewer.autoscroll", value }],
      });
      if (!answer.ok) throw Error(await answer.text());
    }, value);
    await (await read).finished();
    // Its notice would cover the code.
    const notice = page.locator(".messages > div").filter({ hasText: "Middle-click scrolling" });
    await notice.getByLabel("Dismiss").click();
    await notice.waitFor({ state: "detached" });
    await frames(page);
  };
  await speed(300);
  const fast = await travel(0, [130, 16, 10]);
  assert.ok(Math.abs(fast - 3 * far) <= 3, `${fast} px at 300%, and ${far} px at 100%`);
  await speed(0);
  await page.mouse.click(...(await inside(file)), middle);
  await frames(page);
  assert.equal(await mark.count(), 0);
  await speed(100);
  const slow = await travel(0, [130, 80, 2]);
  assert.ok(near > 0 && far > near * 3, `${near} px near and ${far} px far`);
  assert.ok(Math.abs(far - slow) <= 2, `${far} px in 10 frames and ${slow} px in 2`);
  // At full speed one frame passes every row drawn ahead.
  assert.ok((await travel(0, [700, 50, 1])) > 500);
  const back = await travel(0, [-700, 50, 2], [130, 16, 10]);
  assert.ok(Math.abs(far - back) <= 2, `${far} px, but ${back} px after pushing at the top`);
  // Zoomed out, a frame can ask for less than the display's pixel.
  const down = await travel(0, [50, 16, 60]);
  const zoom = (to) =>
    file.evaluate((el, to) => {
      el.style.setProperty("zoom", to, "important");
    }, to);
  await zoom("0.5");
  for (const step of [16, 8]) {
    const up = await travel(700, [-50, step, 960 / step]);
    assert.ok(Math.abs(down + up) <= 4, `${down} px down, but ${up} px up at 50% every ${step} ms`);
  }
  await zoom("");

  for (const [what, end] of [
    ["Escape", () => page.keyboard.press("Escape")],
    ["q", () => page.keyboard.press("q")],
    ["the wheel", () => page.mouse.wheel(0, 1)],
  ]) {
    await start(file, 60, 0);
    await moving(file, "x");
    await end();
    await mark.waitFor({ state: "detached" });
    // The wheel's own pixel can arrive after the event.
    await page.waitForTimeout(100);
    await ended(file, what);
    await scrollAcross(file.locator("[data-side=head] .source").first(), 0);
  }
  // Holding the button scrolls until it is let go.
  const [x, y] = await inside(file);
  await page.mouse.move(x, y);
  await page.mouse.down(middle);
  await page.mouse.move(x, y + 90, { steps: 3 });
  await moving(file, "y");
  await page.mouse.up(middle);
  await ended(file, "letting go");
  // So does another button during the hold.
  await page.mouse.move(x, y);
  await page.mouse.down(middle);
  await mark.waitFor();
  await page.mouse.down();
  await page.mouse.up();
  await page.mouse.up(middle);
  await ended(file, "another button");

  // The two directions can belong to two elements, either one inside the other.
  const nested = page.locator("#nested");
  await page.evaluate(() => {
    const outer = document.createElement("div");
    outer.id = "nested";
    outer.style.cssText =
      "position: fixed; inset: 0 auto auto 0; z-index: 9; width: 200px; overflow: auto hidden";
    const inner = document.createElement("div");
    inner.style.cssText = "width: 2000px; height: 200px; overflow: hidden auto";
    const tall = document.createElement("div");
    tall.style.height = "2000px";
    inner.append(tall);
    outer.append(inner);
    document.body.append(outer);
  });
  await start(nested, 60, 60);
  await moving(nested, "x");
  await moving(nested.locator("> div"), "y");
  // It ends with either of them.
  await nested.evaluate((el) => el.firstElementChild.remove());
  await mark.waitFor({ state: "detached" });
  await nested.evaluate((el) => el.remove());

  // A dialog that opens or closes by itself ends it.
  await start(file, 0, 60);
  await page.evaluate(() => {
    const dialog = document.createElement("dialog");
    dialog.id = "nested";
    dialog.style.cssText = "width: 200px; height: 200px; overflow: auto";
    const tall = document.createElement("div");
    tall.style.height = "2000px";
    dialog.append(tall);
    document.body.append(dialog);
    dialog.showModal();
  });
  await ended(file, "an opening dialog");
  await start(nested, 0, 60);
  await nested.evaluate((el) => el.close());
  await ended(file, "a closing dialog");
  await nested.evaluate((el) => el.remove());

  // The mark stays whole in a corner of the window.
  await page.evaluate(() => {
    const corner = document.createElement("div");
    corner.id = "nested";
    corner.style.cssText =
      "position: fixed; inset: 0; z-index: 999; overflow: auto; scrollbar-width: none";
    const tall = document.createElement("div");
    tall.style.height = "5000px";
    corner.append(tall);
    document.body.append(corner);
  });
  const size = await page.evaluate(() => [innerWidth, innerHeight]);
  for (const [cx, cy] of [
    [1, 1],
    [size[0] - 1, size[1] - 1],
  ]) {
    await page.mouse.click(cx, cy, middle);
    const box = await mark.boundingBox();
    assert.ok(
      box.x >= 0 && box.y >= 0 && box.x + box.width <= size[0] && box.y + box.height <= size[1],
      `the mark is cut off at ${cx}, ${cy}`,
    );
    await page.keyboard.press("Shift");
  }
  await nested.evaluate((el) => el.remove());

  // A side panel and Peek scroll by themselves.
  await file.evaluate((el) => {
    el.scrollTop = 0;
  });
  await point(page, "tally(2)", "tally");
  await page.keyboard.press("v");
  const code = await place(file);
  const peek = page.locator(".peek");
  await start(peek.locator(".excerpt"), 100, 0);
  await moving(peek.locator(".excerpt"), "x");
  await page.keyboard.press("Escape");
  await ended(peek.locator(".excerpt"), "Escape");
  assert.ok(await peek.isVisible(), "Escape closed Peek as well");
  // A list pinned in the code does not carry the code sideways with it.
  await page.keyboard.press("Escape");
  await peek.waitFor({ state: "detached" });
  await point(page, "tally(2)", "tally");
  await page.keyboard.press("w");
  const uses = page.locator(".code .navigationResults .results");
  await uses.locator("button").first().waitFor();
  const behind = await place(file);
  await start(uses, 90, 60);
  await moving(uses, "y");
  assert.deepEqual(await place(file), behind, "the code moved behind the list");
  await page.keyboard.press("Escape");
  await ended(uses, "Escape");
  const name = await file.getAttribute("aria-label");
  const tree = page.locator(".files .tree");
  await start(tree, 0, 40);
  await moving(tree, "y");
  // A key during the press does not hand the rest of it to the file.
  await page.mouse.down();
  await page.keyboard.press("Shift");
  await page.mouse.up();
  await ended(tree, "a click");
  // Give a file the time to open.
  await page.waitForTimeout(200);
  assert.equal(await file.getAttribute("aria-label"), name, "the click opened a file");
  assert.deepEqual(await place(file), code, "the code scrolled too");
  await page.keyboard.press("Escape");

  // A link and a text field keep their middle click. Elsewhere the button's
  // release is cancelled, because Linux pastes on it into the focused field.
  await page.evaluate(() => {
    const link = document.createElement("a");
    Object.assign(link, { href: "#link", textContent: "link" });
    const field = document.createElement("input");
    const both = document.createElement("div");
    both.id = "middle";
    both.append(link, field);
    document.querySelector(".files .tree").prepend(both);
    window.kept = [];
    for (const type of ["mouseup", "auxclick"])
      window.addEventListener(
        type,
        (e) => {
          window.kept.push(!e.defaultPrevented);
          if (type === "auxclick") e.preventDefault();
        },
        true,
      );
  });
  const kept = async (target) => {
    await page.evaluate(() => {
      window.kept = [];
    });
    await target.click(middle);
    return page.evaluate(() => window.kept);
  };
  const own = page.locator("#middle");
  assert.equal((await kept(own.locator("a"))).at(-1), true, "the link lost its middle click");
  assert.equal(await mark.count(), 0, "a link started scrolling");
  assert.deepEqual(await kept(own.locator("input")), [true, true], "the field lost its paste");
  assert.equal(await mark.count(), 0, "a field started scrolling");
  assert.equal((await kept(page.locator("footer").first()))[0], false, "the footer can paste");
  // Nor does it paste when a press on the code ends over a field.
  await page.mouse.move(x, y);
  await page.mouse.down(middle);
  await own.locator("input").hover();
  await page.keyboard.press("Shift");
  await page.evaluate(() => {
    window.kept = [];
  });
  await page.mouse.up(middle);
  assert.equal((await page.evaluate(() => window.kept))[0], false, "the field can paste");
  await own.evaluate((el) => el.remove());
}

async function pinSettings(page, limit, rows) {
  const keys = ["viewer.pin_limit", "viewer.usage_rows"];
  const read = page.waitForResponse(
    (r) =>
      r.url().endsWith("/owner/find_settings") &&
      r.request().postDataJSON().keys?.includes(keys[0]),
  );
  await page.evaluate(
    async (changes) => {
      const { owner } = await import("/session.js");
      const r = await owner("change_settings", { changes });
      if (!r.ok) throw Error("Changing pin settings failed");
    },
    keys.map((key, i) => ({ key, value: [limit, rows][i] })),
  );
  await read;
  await frames(page);
}

async function dragSplit(page, by) {
  const edge = page.getByRole("separator", { name: "Left diff width" });
  const box = await edge.boundingBox();
  const x = box.x + box.width / 2,
    y = box.y + box.height - 45;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + by, y, { steps: 8 });
  await page.mouse.up();
  await page.mouse.move(10, 10);
  await frames(page);
}

// Restoring the viewer isn't a jump. A new layout gets the same side
// and as many whole uses as a list opened there from scratch.
async function freshLists(page, file) {
  const panel = page.locator(".usagePanel");
  const press = (key) => page.keyboard.press(key);
  const open = async () => {
    await point(page, "tally(25)", "tally");
    await press("w");
    await panel.locator(".results button").first().waitFor();
    await page.mouse.move(10, 10);
    await frames(page);
  };
  const placed = () =>
    panel.evaluate((el) => {
      const list = el.querySelector(".results");
      const box = list.getBoundingClientRect();
      const rows = [...list.querySelectorAll("button")].filter((button) => {
        const r = button.getBoundingClientRect();
        return r.top >= box.top - 1 && r.bottom <= box.bottom + 1;
      });
      return { arrow: el.dataset.arrow, rows: rows.length };
    });
  for (const rows of [30, 8]) {
    const compare = async (event) => {
      await frames(page);
      const before = await placed();
      await press("Escape");
      await panel.waitFor({ state: "detached" });
      await open();
      const fresh = await placed();
      assert.deepEqual(before, fresh, JSON.stringify({ rows, event, before, fresh }));
    };
    await page.setViewportSize({ width: 1440, height: 870 });
    await pinSettings(page, 3, rows);
    await open();
    await press("s");
    await page.locator(".code.split").waitFor();
    await compare("split");
    await press("y");
    await compare("wrap");
    await press("y");
    await compare("unwrap");
    await page.setViewportSize({ width: 1440, height: 900 });
    await compare("resize");
    await dragSplit(page, -155);
    await compare("wider");
    await dragSplit(page, 155);
    await compare("narrower");
    if (rows === 30) {
      // This time there really is a jump, to a line under the list.
      await press("Control+g");
      await page.getByLabel("Line number").fill("1");
      await press("Enter");
      await file.locator('.row.active[data-row="0"]').waitFor();
      await frames(page);
      const first = await nameBox(file, "function tally", "function", "head");
      assert.ok((await panel.boundingBox()).y >= first.bottom - 1);
    }
    await press("Escape");
    await press("s");
    await page.locator(".code:not(.split)").waitFor();
  }
}

// The parser's uses, opened from the keyboard with no card to inherit.
export async function listsAtTheName(page, review, window) {
  const original = window ? await window.evaluate((w) => w.getContentSize()) : page.viewportSize();
  const resize = (width, height) =>
    window
      ? window.evaluate((w, size) => w.setContentSize(...size), [width, height])
      : page.setViewportSize({ width, height });
  const press = (key) => page.keyboard.press(key);
  const panel = page.locator(".usagePanel");
  const results = panel.locator(".results");
  try {
    await resize(1280, 840);
    await page.goto(review.items[0].url);
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
    await press("Control+p");
    await page.getByRole("combobox", { name: "Find a file" }).fill("locations.ts");
    await page.locator(".finder .option").filter({ hasText: "locations.ts" }).first().click();
    const file = page.locator('.code[aria-label="locations.ts"]');
    const line = file.locator("[data-side=head] .source").filter({ hasText: "tally(5)" }).first();
    await line.waitFor();
    if (await page.locator(".code.split").count()) await press("s");
    await page.locator(".code:not(.split)").waitFor();
    if (!window) {
      const wrapped = await file.evaluate((el) => el.classList.contains("wrap"));
      if (wrapped) await press("y");
      await page.locator(".code:not(.wrap)").waitFor();
      const size = page.viewportSize();
      await freshLists(page, file);
      await page.setViewportSize(size);
      if (wrapped) await press("y");
    }
    await line.evaluate((el) => el.scrollIntoView({ block: "center" }));
    // The distance from the name to the list's nearer edge.
    const offset = async (text = "tally(5)") => {
      const name = await nameBox(file, text, "tally", "head");
      const box = await panel.evaluate((el) => {
        const r = el.getBoundingClientRect();
        return [el.dataset.arrow === "down" ? r.bottom : r.top, el.dataset.arrow];
      });
      return [Math.round(box[0] - name.top), box[1]];
    };
    // The list keeps its arrow and follows a wheel scroll.
    const follows = async (by) => {
      const at = await offset();
      assert.notEqual(at[1], "", "the list lost its name");
      const code = page.locator(".code");
      const { x, y, height } = await code.boundingBox();
      const top = await code.evaluate((el) => el.scrollTop);
      // Over the line numbers, which no list covers.
      await page.mouse.move(x + 10, y + height / 2);
      await page.mouse.wheel(0, by);
      await page.waitForFunction(
        (top) => document.querySelector(".code").scrollTop === top,
        top + by,
      );
      await frames(page);
      assert.deepEqual(await offset(), at);
    };
    // Inside the code pane, whatever its state.
    const contained = () =>
      panel.evaluate((el) => {
        const box = el.getBoundingClientRect();
        const code = document.querySelector(".code");
        const view = code.getBoundingClientRect();
        return (
          box.left >= view.left - 1 &&
          box.right <= Math.min(view.left + code.clientWidth, innerWidth) + 1 &&
          box.top >= view.top - 1 &&
          box.bottom <= Math.min(view.top + code.clientHeight, innerHeight) + 1
        );
      });
    const popups = page.locator(".locations:visible, .signature:visible");
    // Back over the same name: no second card. A click would select the name,
    // and that keeps the card away by itself.
    await point(page, "tally(5)", "tally");
    await press("w");
    await results.locator("button").nth(3).waitFor();
    await follows(40);
    await moveToName(page, "tally(5)", "tally", "head");
    await page.waitForTimeout(400);
    assert.equal(await popups.count(), 1);
    await press("Escape");
    await panel.waitFor({ state: "detached" });

    await page.mouse.dblclick(...(await point(page, "tally(5)", "tally")));
    await page.mouse.move(10, 10);
    await page.locator(".signature").waitFor({ state: "hidden" });
    await press("w");
    await results.locator("button").nth(3).waitFor();
    assert.equal(await popups.count(), 1);
    await atTheName(page, panel);
    const row = results.locator("button").nth(3);
    const number = await row.locator("small").textContent();
    await rowKeys(
      page,
      row,
      new RegExp(`head · line ${number}(?!\\d)`),
      file.locator(`.row.active[data-row="${Number(number) - 1}"]`),
    );
    // Opening a result leaves the list with its name, inside the code pane
    // as the window shrinks and grows again. Playwright may have scrolled the
    // code to reach the row.
    await file.evaluate((el) => {
      el.scrollTop = 40;
    });
    await follows(-40);
    for (const [width, height] of [
      [560, 400],
      [1440, 900],
    ]) {
      await resize(width, height);
      await page.waitForFunction((width) => innerWidth === width, width);
      await frames(page);
      assert.ok(await contained(), `outside the code pane at ${width}x${height}`);
    }
    await follows(40);
    await press("Escape");
    // In a comparison the list stays in its own side's pane.
    await resize(800, 800);
    await page.waitForFunction(() => innerWidth === 800);
    await press("s");
    await page.locator(".code.split").waitFor();
    await line.evaluate((el) => el.scrollIntoView({ block: "center" }));
    await page.mouse.move(10, 10);
    await point(page, "tally(5)", "tally");
    await press("w");
    await results.locator("button").first().waitFor();
    await frames(page);
    assert.ok(
      await panel.evaluate((el) => {
        const box = el.getBoundingClientRect();
        const head = document
          .querySelector(".code.split .row [data-side=head]")
          .getBoundingClientRect();
        return box.left >= head.left - 1 && box.right <= head.right + 1;
      }),
      "the list left its side of the comparison",
    );
    await press("Escape");
    // Find takes the first line out of view. A list open there stays, also in
    // another layout.
    await file.evaluate((el) => el.scrollTo(0, 0));
    await frames(page);
    await point(page, "function tally", "tally");
    await press("w");
    await results.locator("button").first().waitFor();
    await press("Control+f");
    await page.locator(".findBar").waitFor();
    await file.focus();
    await press("s");
    await page.locator(".code:not(.split)").waitFor();
    await results.locator("button").first().waitFor();
    await press("Escape");
    await press("Escape");
    // A pane that gets lower gets no more empty room below a short file.
    await page.goto(review.items[1].url);
    const short = page.locator('.code[aria-label="more.ts"]');
    await short.locator(".source").first().waitFor();
    await press("Control+f");
    await page.locator(".findBar").waitFor();
    await short.focus();
    const room = () => short.evaluate((el) => el.scrollHeight - el.clientHeight);
    const lower = async (height) => {
      await short.evaluate((el, height) => {
        el.parentElement.style.maxHeight = height;
      }, height);
      await frames(page);
    };
    // As Find opened, and in another layout, which draws the code again.
    for (const again of [false, true]) {
      if (again) {
        await press("s");
        await page.locator(".code.split").waitFor();
      }
      const was = await room();
      assert.ok(was > 0);
      await lower("300px");
      assert.ok((await room()) <= was + 1, `${await room()} px of room, ${was} px before`);
      await lower("");
    }
    await press("Escape");
    await frames(page);
    assert.equal(await room(), 0);
    await press("s");
    await page.locator(".code:not(.split)").waitFor();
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
        pause.resolve();
        await release.promise;
        return route.continue();
      }
      const response = await route.fetch();
      const batch = await response.json();
      if (!batch.pending) {
        batch.links = batch.links.filter((link) => link.line < 6);
        batch.next = batch.links.length;
      }
      return route.fulfill({ response, json: batch });
    }
    assert.notEqual(action, "definition", "Go should reuse the file's pending lookup");
    return route.continue();
  });
  try {
    await page.goto(review.items[0].url);
    await pause.promise;
    await moveToName(page, "obj.find", "find", "head");
    await page.locator(".signature").filter({ hasText: "Resolving" }).waitFor();
    assert.equal(resumed, true);
    await page.keyboard.press("g");
    assert.equal(await page.locator(".followMessage").count(), 0);
    await point(page, "math.compute", "compute");
    assert.equal(await page.locator(".documentation").textContent(), "Adds 2 to <value> 🍐");
    release.resolve();
    await point(page, "obj.find", "find");
    await page.locator(".candidateRow").first().waitFor();
    assert.equal(await page.locator(".locations").count(), 0);
    await point(page, "math.compute", "compute");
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
    await moveToName(page, "math.compute", "local", "head");
    assert.equal(await page.evaluate(() => CSS.highlights.has("follow")), false);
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
      // The buttons fill the header down to its line.
      const buttons = await dialog.locator(".refHead").evaluate((head) => {
        const bar = head.getBoundingClientRect();
        return [...head.querySelectorAll("button")].map((button) => {
          const { top, bottom, height } = button.getBoundingClientRect();
          return { gap: Math.max(top - bar.top, bar.bottom - bottom), height };
        });
      });
      assert.equal(buttons.length, 2);
      // A header that shrinks around small buttons leaves no gap either.
      for (const { gap, height } of buttons)
        assert.ok(gap < 1.5 && height > 35, `${gap} px beside a button of ${height} px`);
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
    await open("v", /def median\(data\)/, "q");
    page.off("request", listen);
    assert.equal(requests.length, 2, JSON.stringify(requests));
    assert.match(requests[0], /\/assets\/bltinmodule/);
    assert.match(requests[1], /\/assets\/statistics/);
    await point(page, "total =", "sum");
    await press("w");
    await page.locator(".locations .provenance").filter({ hasText: "Possible uses" }).waitFor();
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
    if (!window) {
      // A jump to an empty file opens it, in Peek and in the viewer.
      await point(page, "from shop", "hollow");
      await press("v");
      await page.locator(".peek").filter({ hasText: "empty file" }).waitFor();
      await press("Escape");
      await press("g");
      const empty = page.locator(".readingSurface .empty");
      await empty.filter({ hasText: /^Empty file$/ }).waitFor();
      await press("Alt+ArrowLeft");
      await page.locator('.code[aria-label="sales.py"] .source').first().waitFor();
    }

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
    if (!window) {
      await changeDelay(page, 0);
      // It fades scrolled as it was, also when the browser asks it to close, and
      // is gone after that.
      await motion(page, "Full");
      await page.locator(':root[data-motion="Full"]').waitFor();
      await press("g");
      await dialog.waitFor();
      const [before, after] = await dialog.evaluate(async (node) => {
        const source = node.querySelector(".refSource");
        source.scrollTo(120, source.scrollTop);
        const at = () => [source.scrollLeft, source.scrollTop];
        const before = at();
        node.requestClose();
        await undefined;
        return [before, document.querySelector(".reference.leaving") && at()];
      });
      assert.ok(before[0] > 0 && before[1] > 0, `${before}`);
      assert.deepEqual(after, before);
      await page.locator(".reference").waitFor({ state: "detached" });
      await motion(page);
      await page.locator(':root[data-motion="None"]').waitFor();
      // The version keeps clear of the top edge on a line of its own.
      await change(page, "viewer.interface_scale", 150);
      await page.waitForFunction(
        () =>
          getComputedStyle(document.documentElement).getPropertyValue("--interface-scale") ===
          "1.5",
      );
      await resize(420, 900);
      await point(page, "total =", "sum");
      await card.waitFor();
      await press("g");
      await dialog.waitFor();
      const above = await dialog.locator(".refHead").evaluate((head) => {
        const version = head.querySelector(".provenance").getBoundingClientRect();
        return version.top - head.getBoundingClientRect().top;
      });
      assert.ok(above > 5, `${above} px above the version`);
      await press("Escape");
      await change(page, "viewer.interface_scale");
    }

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
    await card.locator(".provenance").filter({ hasText: "Unresolved" }).waitFor();
    assert.equal(await page.evaluate(() => CSS.highlights.has("follow")), false);
    assert.match(await card.textContent(), /chars.*No definition found/);
    assert.deepEqual(requests, []);
    page.off("request", listen);
    await point(page, ".chars()", "chars");
    await press("g");
    await page.locator(".followMessage").filter({ hasText: "Rust standard library" }).waitFor();
    assert.equal(await dialog.count(), 0);
    await press("Escape");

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
    if (!window) {
      await explore("stock.go");
      await point(page, "errors.New", "errors");
      await card.locator(".provenance").filter({ hasText: "External" }).waitFor();
      assert.match(await card.textContent(), /"errors".*stock\.go · 3/);
      await press("g");
      await page.locator(".row.active").filter({ hasText: 'import "errors"' }).waitFor();
    }
    await formattedExamples(page, review, resize, point);
  } finally {
    page.off("request", listen);
    await resize(...(window ? original : [original.width, original.height]));
  }
}

export async function setupPins(page, review, window, path = "invoice.ts") {
  const resize = async (width, height) => {
    if (window) await window.evaluate((w, size) => w.setContentSize(...size), [width, height]);
    else await page.setViewportSize({ width, height });
    await page.waitForFunction((w) => innerWidth === w, width);
    await frames(page);
  };
  const press = (key) => page.keyboard.press(key);
  await resize(1440, 900);
  await page.goto(review.items[0].url);
  await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
  await press("Control+p");
  await page.getByRole("combobox", { name: "Find a file" }).fill(path);
  await page.locator(".finder .option").filter({ hasText: path }).first().click();
  const file = page.locator(`.code[aria-label="${path}"]`);
  await file.locator(".source").first().waitFor();
  await file.focus();
  if (await page.locator(".code.split").count()) await press("s");
  await page.locator(".code:not(.split)").waitFor();
  if (await page.locator(".code.wrap").count()) await press("y");
  await page.locator(".code:not(.wrap)").waitFor();
  const panels = page.locator(".navigationResults");
  async function pin(line, name, key = "w") {
    await point(page, line, name);
    await page.locator(".signature").waitFor();
    await press(key);
    await panels.last().locator(".results button").first().waitFor();
    await frames(page);
  }
  return { file, press, panels, pin, resize };
}

// An open list scrolls as if it were printed in the code: at every small
// step it is as far from its name as when it opened, in the same size, until
// both have left the pane and again on the way back.
async function fixedLists(page, review) {
  const { file, press, panels, pin, resize } = await setupPins(
    page,
    review,
    undefined,
    "counts.ts",
  );
  await resize(1280, 700);
  const read = (lines) =>
    file.evaluate(async (code, lines) => {
      await new Promise(requestAnimationFrame);
      const view = code.getBoundingClientRect();
      const lists = [...document.querySelectorAll(".navigationResults")];
      return lines.map((line, i) => {
        const text = `countCalls(${line});`;
        const source = [...code.querySelectorAll("[data-side=head] .source")].find((el) =>
          el.textContent.trimStart().startsWith(text),
        );
        const { left, top, width, height } = lists[i].getBoundingClientRect();
        const range = document.createRange();
        if (source) range.selectNodeContents(source);
        const name = source && range.getBoundingClientRect();
        return {
          arrow: lists[i].dataset.arrow,
          list: [left, top, width, height],
          by: name && [left - name.left, top - name.top],
          gone:
            !name ||
            name.right < view.left ||
            name.bottom < view.top ||
            name.top > view.top + code.clientHeight,
        };
      });
    }, lines);
  // Take the steps out and back, or go until the names are gone and return.
  async function travel(what, lines, out, back, steps) {
    const start = await read(lines);
    const step = async (move) => {
      await move();
      const now = await read(lines);
      for (const [i, at] of now.entries()) {
        const { arrow, list, by } = start[i];
        const same = (a, b) => a.every((v, n) => Math.abs(v - b[n]) <= 1);
        assert.ok(
          arrow && at.arrow === arrow && same(at.list.slice(2), list.slice(2)),
          JSON.stringify({ what, line: lines[i], from: start[i], at }),
        );
        if (at.by) assert.ok(same(at.by, by), JSON.stringify({ what, line: lines[i], by, at }));
      }
      return now;
    };
    let taken = 0;
    for (let now = start; steps ? taken < steps : !now.every((at) => at.gone); taken++) {
      assert.ok(taken < 60, `${what}: the names stayed in view`);
      now = await step(out);
    }
    while (taken--) await step(back);
  }
  const wheel = (x, y) => () => page.mouse.wheel(x, y);
  const rest = async () => {
    const view = await file.boundingBox();
    await page.mouse.move(view.x + 6, view.y + view.height / 2);
  };
  // Bring a line to a height in the pane.
  const place = async (line, at) => {
    await rest();
    await file.evaluate((code, line) => {
      const height = parseFloat(getComputedStyle(code).lineHeight);
      code.scrollTop = line * height - code.clientHeight / 2;
    }, line);
    await frames(page);
    await file.locator(`#row-${line}`).waitFor();
    const name = await nameBox(file, `countCalls(${line})`, "countCalls", "head");
    await file.evaluate(
      (code, { top, at }) => {
        code.scrollTop += top - code.getBoundingClientRect().top - code.clientHeight * at;
      },
      { top: name.top, at },
    );
    await frames(page);
  };
  for (const [key, layout] of [
    ["", ".code:not(.split):not(.wrap)"],
    ["s", ".code.split:not(.wrap)"],
    ["y", ".code.split.wrap"],
    ["s", ".code.wrap:not(.split)"],
  ]) {
    if (key) await press(key);
    await page.locator(`${layout} .source`).first().waitFor();
    await place(36, 0.1);
    await pin("countCalls(36)", "countCalls");
    await rest();
    await travel(`${layout} from the top`, [36], wheel(0, 50), wheel(0, -50));
    for (const [out, back] of [
      ["ArrowDown", "ArrowUp"],
      ["PageDown", "PageUp"],
    ])
      await travel(
        `${layout} ${out}`,
        [36],
        () => press(out),
        () => press(back),
        3,
      );
    await press("Escape");
    await place(36, 0.85);
    await pin("countCalls(36)", "countCalls");
    await rest();
    await travel(`${layout} from the bottom`, [36], wheel(0, -50), wheel(0, 50));
    await press("Escape");
  }
  await press("y");
  await page.locator(".code:not(.split):not(.wrap) .source").first().waitFor();
  await place(36, 0.5);
  for (const line of [30, 36, 42]) await pin(`countCalls(${line})`, "countCalls");
  await rest();
  await travel("three lists", [30, 36, 42], wheel(0, 60), wheel(0, -60));
  // The browser moves them, so they can't trail the code.
  const moved = await panels.evaluateAll((lists) => {
    const top = () => lists.map((el) => el.getBoundingClientRect().top);
    const before = top();
    document.querySelector(".code").scrollTop += 30;
    return top().map((y, i) => before[i] - y);
  });
  assert.deepEqual(moved, [30, 30, 30]);
  // The oldest docks and returns. It stays below the newer ones, also when a
  // second jump finds the banner in place and leaves them where they are.
  const oldest = await panels.first().elementHandle();
  const from = await file.evaluate((code) => code.scrollTop);
  for (const n of [1200, 1199]) {
    await panels.first().hover({ position: { x: 200, y: 5 } });
    await press("Shift+F8");
    await file
      .locator(".row.active")
      .filter({ hasText: `countCalls(${n})` })
      .waitFor();
    await page.waitForFunction((el) => !el.dataset.arrow, oldest);
    await rest();
    await file.evaluate((code, y) => {
      code.scrollTop = y;
    }, from);
    await page.waitForFunction((el) => el.dataset.arrow, oldest);
    assert.ok(await panels.first().evaluate((el, oldest) => el === oldest, oldest));
  }
  for (let i = 0; i < 3; i++) await press("Escape");

  // Rows that arrive while the name is out of view leave the list there.
  await place(36, 0.2);
  const answer = Promise.withResolvers();
  const hold = async (route) => {
    if (route.request().postDataJSON().action === "references") await answer.promise;
    await route.continue();
  };
  await page.route("**/owner/navigation", hold);
  try {
    await routesApply(page);
    await point(page, "countCalls(36)", "countCalls");
    await press("w");
    await panels.getByText("Finding uses…").waitFor();
    await rest();
    const top = await file.evaluate((code) => code.scrollTop);
    const scroll = async (y) => {
      await file.evaluate((code, y) => {
        code.scrollTop = y;
      }, y);
      await frames(page);
    };
    await scroll(top + 2000);
    answer.resolve();
    await panels.locator(".results button").first().waitFor({ state: "attached" });
    await frames(page);
    const view = await file.boundingBox();
    assert.ok((await panels.boundingBox()).y < view.y - 100, "the list came back without its name");
    await scroll(top);
    assert.equal(await wholeUses(panels), 8);
    // A row followed out of view docks the list. It returns to its name.
    const [{ by }] = await read([36]);
    await scroll(top + 2000);
    await press("Shift+F8");
    await file.locator(".row.active").filter({ hasText: "countCalls(1200)" }).waitFor();
    await page.locator(".banner").filter({ hasText: "line 1201" }).waitFor();
    await frames(page);
    assert.equal(await panels.getAttribute("data-arrow"), "");
    await scroll(top);
    // Its rows can have to load again.
    await nameBox(file, "countCalls(36)", "countCalls", "head");
    const [back] = await read([36]);
    assert.ok(
      back.arrow && back.by.every((v, i) => Math.abs(v - by[i]) <= 1),
      JSON.stringify(back),
    );
  } finally {
    answer.resolve();
    await page.unroute("**/owner/navigation", hold);
  }
  await press("Escape");

  // Going to a line beside a list the pane cuts off leaves the list there.
  await place(30, 0.3);
  await pin("countCalls(30)", "countCalls");
  await rest();
  await file.evaluate((code) => {
    code.scrollTop -= 330;
  });
  await frames(page);
  const cut = await panels.boundingBox();
  await press("Control+g");
  await page.keyboard.type("25");
  await press("Enter");
  await file.locator(".row.active").filter({ hasText: "countCalls(24)" }).waitFor();
  await frames(page);
  assert.deepEqual(await panels.boundingBox(), cut);
  await press("Escape");

  // Moving onto a list closes the card of another name.
  await place(30, 0.3);
  await pin("countCalls(30)", "countCalls");
  await point(page, "countCalls(28)", "countCalls");
  await page.locator(".signature").waitFor();
  await panels.locator(".usageDeclaration").hover();
  await page.locator(".signature").waitFor({ state: "hidden" });
  // Enter on a row opens it, also while Find would step to its next match.
  await press("f");
  await page.getByLabel("Search in the file", { exact: true }).waitFor();
  await panels.locator(".results button").nth(3).focus();
  await press("Enter");
  await panels.locator(".results button").nth(3).and(page.locator(".chosen")).waitFor();
  await file.focus();
  for (let i = 0; i < 2; i++) await press("Escape");

  // A name the edge of the pane cuts through still gets its list beside it.
  await place(36, 0);
  await file.evaluate((code) => {
    code.scrollTop += 8;
  });
  await frames(page);
  const sliver = await nameBox(file, "countCalls(36)", "countCalls", "head");
  await page.mouse.move(sliver.x, sliver.bottom - 3);
  await press("w");
  await panels.locator(".results button").first().waitFor();
  assert.equal(await panels.getAttribute("data-arrow"), "left");
  const above = (await file.boundingBox()).y - (await panels.boundingBox()).y;
  assert.ok(above < 1, `the pane cut ${above} px off the list`);
  await press("Escape");

  // Peek can take the room the name was in. The list stays for its next row.
  await place(40, 0.9);
  await pin("countCalls(40)", "countCalls");
  await panels.locator(".results button").first().hover();
  await press("v");
  await page.locator(".peek").waitFor();
  await page.waitForFunction(() => !document.querySelector(".navigationResults").dataset.arrow);
  for (let i = 0; i < 2; i++) await press("Escape");

  // In a short window a list inside Peek opens whole, also for a name below
  // the middle with too little room on either side.
  await resize(520, 520);
  await place(36, 0.2);
  await point(page, "countCalls(36)", "countCalls");
  await press("v");
  const excerpt = page.locator(".peek .excerpt");
  for (const above of ["0", "7rem"]) {
    await excerpt.evaluate((el, above) => {
      el.style.paddingTop = above;
    }, above);
    const inner = await textBox(excerpt.locator(".definition > code"), "countCalls");
    await page.mouse.move((inner.left + inner.right) / 2, inner.y);
    await press("w");
    await panels.locator(".results button").first().waitFor();
    await frames(page);
    const shown = await panels.boundingBox();
    const [room, all] = [await excerpt.boundingBox(), await page.locator(".peek").boundingBox()];
    assert.ok(
      shown.y >= room.y && shown.y + shown.height <= all.y + all.height,
      JSON.stringify({ above, shown, room, all }),
    );
    await press("Escape");
    await panels.waitFor({ state: "hidden" });
  }
  await press("Escape");
}

// Each occurrence has its own card, cursor, request and attachment.
export async function closingLetter(page, review, window) {
  const press = (key) => page.keyboard.press(key);
  const code = page.locator(".code");
  const selected = () =>
    page.evaluate(() => Array.from(CSS.highlights.get("selection") ?? [], String).join(""));
  const closed = async (what, key = "q") => {
    await what.waitFor();
    await press(key);
    await what.waitFor({ state: "hidden" });
  };
  const list = page.locator(".navigationResults");
  const peek = page.locator(".peek");
  const comment = page.locator(".blurb");
  const text = comment.locator("textarea");
  const palette = page.getByRole("dialog", { name: "Commands and keys" });
  await page.goto(review.items[0].url);
  await page.mouse.click(...(await point(page, "twice(local)", "twice")));

  // Closing follows the order of Escape and keeps the selected name.
  await press("w");
  await list.waitFor();
  await code.focus();
  await press("v");
  await peek.waitFor();
  await press("Shift+q");
  await press("Control+Alt+q");
  assert.equal(await peek.count(), 1);
  assert.equal(await list.count(), 1);
  // Holding the letter closes one of them.
  for (let i = 0; i < 3; i++) await page.keyboard.down("q");
  await page.keyboard.up("q");
  await peek.waitFor({ state: "hidden" });
  assert.equal(await list.count(), 1);
  await closed(list);
  assert.equal(await selected(), "twice");
  await press("q");
  assert.equal(await selected(), "twice");
  assert.ok(await code.evaluate((el) => el === document.activeElement));

  await press("f");
  const field = page.getByLabel("Search in the file", { exact: true });
  await field.fill("");
  await press("q");
  assert.equal(await field.inputValue(), "q");
  await code.focus();
  await closed(field);
  // Some windows start in a text field. The last column moves the focus off it.
  const settings = page.getByRole("dialog", { name: "Settings" });
  const launcher = page.getByRole("region", { name: "Launcher" });
  const filters = page.getByRole("group", { name: "File filters" });
  const picker = page.locator(".picker");
  const choice = picker.locator(".choices button").first();
  for (const [key, opened, focus] of [
    ["i", page.getByRole("region", { name: "Review summary" })],
    ["Shift+i", page.getByRole("region", { name: "Repository indexes" })],
    ["t", page.locator(".feedbackMenu")],
    ["Control+,", settings, settings.locator(".cap button")],
    ["Shift+l", launcher, launcher.getByRole("button", { name: /Back to code/ })],
    ["Shift+e", filters, filters.getByRole("checkbox")],
    [page.getByRole("button", { name: "At", exact: true }), picker, choice],
    [page.getByRole("button", { name: "Compare with", exact: true }), picker, choice],
  ]) {
    await (typeof key === "string" ? press(key) : key.click());
    await opened.waitFor();
    await focus?.focus();
    await closed(opened);
    await code.focus();
  }
  await page.mouse.click(...(await point(page, "obj.pick", "pick")));
  await press("g");
  await closed(page.locator(".definitionPanel"));
  const size = await window.evaluate((w) => w.getContentSize());
  await window.evaluate((w) => w.setContentSize(700, 700));
  await page.waitForFunction(() => innerWidth === 700);
  // The app hides the panel at this width, sometimes after the page has resized.
  const side = page.locator("aside");
  await side.waitFor({ state: "hidden" });
  await press("[");
  await closed(side);
  await window.evaluate((w, size) => w.setContentSize(...size), size);
  await page.waitForFunction((width) => innerWidth === width, size[0]);
  await press("Control+p");
  const finder = page.getByLabel("Find a file", { exact: true }).locator("input");
  await finder.waitFor();
  const opened = page.locator("dialog.lookup");
  await opened.evaluate((el) => Promise.all(el.getAnimations().map((a) => a.finished)));
  const place = await finder.boundingBox();
  await press("q");
  assert.equal(await finder.inputValue(), "q");
  // The field fills the window, which stays where it is while its list changes.
  await finder.fill("no such file");
  await page.waitForFunction(() => !document.querySelector(".finder .option"));
  assert.deepEqual(await finder.boundingBox(), place);
  const { width } = await opened.boundingBox();
  assert.ok(place.width > width - 40, `the field takes ${place.width} of ${width} px`);
  await closed(finder, "Escape");

  await point(page, "twice(local)", "twice");
  await press("c");
  await text.waitFor();
  await press("q");
  // The dialog returns focus to the draft, which must not get the letter.
  await press("Control+Shift+p");
  await press("q");
  assert.equal(await palette.getByRole("combobox").inputValue(), "q");
  await palette.getByRole("combobox").fill("");
  const close = palette.locator(".cap button");
  await palette.getByRole("option", { name: "Keep draft and close", exact: true }).waitFor();
  await close.focus();
  for (let i = 0; i < 3; i++) await page.keyboard.down("q");
  await page.keyboard.up("q");
  await palette.waitFor({ state: "hidden" });
  assert.equal(await text.inputValue(), "q");
  // Letters belong to the comment, also with the focus on a button of its box.
  await comment.getByRole("button", { name: "Close", exact: true }).focus();
  await press("q");
  assert.equal(await text.inputValue(), "qq");
  await text.fill("");
  await closed(comment, "Escape");
}

export async function pinnedLists(page, review, window) {
  const original = window ? await window.evaluate((w) => w.getContentSize()) : page.viewportSize();
  const { pin, panels, resize, press, file } = await setupPins(page, review, window);
  const away = () => page.mouse.move(8, 8);
  const names = [
    ["lineTotal(12)", "lineTotal"],
    ["salesTax(net);", "salesTax"],
    ["format(net", "format"],
  ];
  const labels = () => panels.locator("strong.cut").allTextContents();
  async function aimed() {
    await frames(page);
    const anchors = await Promise.all(
      names.map(([line, word]) => nameBox(file, line, word, "head")),
    );
    const ok = await panels.evaluateAll(
      (els, names) =>
        els.map((el, i) => {
          const r = el.getBoundingClientRect(),
            side = el.dataset.arrow;
          const tip = parseFloat(el.style.getPropertyValue("--tip"));
          const name = names[i];
          return (
            !!side &&
            (side === "left"
              ? r.top + tip >= name.top && r.top + tip <= name.bottom
              : Math.abs(r.left + tip - name.x) < 2) &&
            names.every(
              (n) =>
                n.bottom <= r.top || n.top >= r.bottom || n.right <= r.left || n.left >= r.right,
            )
          );
        }),
      anchors,
    );
    assert.deepEqual(ok, [true, true, true]);
  }
  try {
    // Leave room for the extra toolbar line at 620 px while keeping all
    // three names visible even when the desktop limits the window height.
    const offset = await file.evaluate((el) => {
      const last = el.querySelector('.row[data-row="27"]').getBoundingClientRect();
      el.scrollTop = Math.max(
        0,
        last.bottom - el.getBoundingClientRect().top - el.clientHeight + 40,
      );
      return el.scrollTop;
    });
    await frames(page);
    for (const name of names) await pin(...name);
    await away();
    await aimed();
    await file.evaluate((el) => {
      el.scrollTop = Math.max(50, el.scrollTop + 30);
    });
    await scrollAcross(file, 75);
    await aimed();
    await scrollAcross(file, 0);
    await file.evaluate((el, top) => {
      el.scrollTop = top;
    }, offset);
    await aimed();
    // The button has a real hit target inside each card, clear of its
    // first result and of the arrow even with a wrapped heading.
    for (const width of [620, 900]) {
      await resize(width, 900);
      await aimed();
      const clear = await panels.evaluateAll((els) =>
        els.map((el) => {
          const close = el.querySelector('[aria-label="Close locations"]');
          const r = close.getBoundingClientRect(),
            box = el.getBoundingClientRect();
          return (
            box.right - r.right < 10 &&
            r.top - box.top < 10 &&
            r.width >= 22 &&
            r.height >= 22 &&
            r.bottom <= el.querySelector(".results button").getBoundingClientRect().top &&
            close.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2))
          );
        }),
      );
      assert.deepEqual(clear, [true, true, true]);
    }
    const narrow = await panels.evaluateAll((els) => els.map((el) => el.offsetWidth));
    await resize(1440, 900);
    // The lists use the width that the pane gets back.
    const wide = await panels.evaluateAll((els) => els.map((el) => el.offsetWidth));
    assert.ok(
      wide.every((width, i) => width > narrow[i] + 100),
      JSON.stringify({ narrow, wide }),
    );
    await panels.first().locator(".results button").first().hover();
    await press("f");
    const field = page.getByLabel("Search in the file", { exact: true });
    await field.waitFor();
    assert.equal(await field.inputValue(), "lineTotal");
    await field.focus();
    await press("Escape");
    await panels.first().locator(".results button").first().hover();
    await press("ArrowDown");
    await panels.first().locator(".chosen").waitFor();
    assert.equal(await panels.locator(".chosen").count(), 1);
    await away();
    await press("Shift+F8");
    await panels.last().locator(".chosen").waitFor();
    assert.equal(await panels.locator(".chosen").count(), 2);
    await panels.nth(1).locator(".locationCount").hover();
    await press("Escape");
    assert.deepEqual(await labels(), [
      "Where used · lineTotal · head",
      "Where used · format · head",
    ]);
    await away();
    await press("Escape");
    assert.equal(await panels.count(), 1);
    await panels.getByRole("button", { name: "Close locations" }).click();
    assert.equal(await panels.count(), 0);
    assert.ok(await file.evaluate((el) => el.contains(document.activeElement)));

    // Both fit beside a more deeply indented name, even when a resize
    // puts that name where the second list would otherwise go.
    await pin("items.deduct", "deduct", "g");
    await pin(...names[0]);
    await away();
    await resize(1190, 900);
    const deep = await nameBox(file, "items.deduct", "deduct", "head");
    assert.ok(
      await panels.evaluateAll(
        (els, right) =>
          els.every(
            (el) => el.dataset.arrow === "left" && el.getBoundingClientRect().left >= right,
          ),
        deep.right,
      ),
    );
    await press("Escape");
    await press("Escape");
    await resize(1440, 900);

    // Keys keep targeting selected code while a different occurrence is pinned.
    await pin(...names[0]);
    const due = await point(page, ...names[1]);
    await page.mouse.click(...due);
    await press("w");
    await panels.nth(1).locator(".results button").first().waitFor();
    assert.deepEqual(await labels(), [
      "Where used · lineTotal · head",
      "Where used · salesTax · head",
    ]);
    await away();
    await point(page, ...names[1]);
    await frames(page);
    assert.equal(await page.locator(".signature").count(), 0);
    const formatted = await point(page, ...names[2]);
    await page.mouse.click(...formatted);
    await press("f");
    await field.waitFor();
    assert.equal(await field.inputValue(), "format");
    await field.focus();
    await press("Escape");
    await frames(page);
    const mark = await nameBox(file, ...names[2], "head");
    const y = (mark.top + mark.bottom) / 2;
    await page.mouse.move(mark.left + 1, y);
    await page.mouse.down();
    await page.mouse.move(mark.right - 1, y, { steps: 4 });
    await page.mouse.up();
    assert.equal(
      await page.evaluate(() => CSS.highlights.get("selection")?.values().next().value.toString()),
      "format",
    );
    await page.mouse.click(...(await moveToName(page, ...names[2], "head")));
    await press("g");
    await file.locator(".row.active").filter({ hasText: "function format" }).waitFor();
    assert.equal(await panels.count(), 2);
    // Jumping changes Back history. The pin still belongs to the same name.
    await panels.first().locator(".locationCount").hover();
    await press("w");
    await panels.last().filter({ hasText: "lineTotal · head" }).waitFor();
    assert.deepEqual(await labels(), [
      "Where used · salesTax · head",
      "Where used · lineTotal · head",
    ]);
    await away();
    await press("Escape");
    await press("Escape");
    const shown = () => wholeUses(panels.last());
    // A short hover card can sit near the bottom. Its list needs the
    // space above it in the same column, on opening and as the name moves.
    const scrollTo = async (top) => {
      await away();
      await file.evaluate((el, y) => {
        el.scrollTop = y;
      }, top);
      await frames(page);
    };
    for (const width of [1440, 900]) {
      await resize(width, 900);
      const missing = await page.evaluate(() => Math.max(0, 900 - innerHeight));
      for (const count of [1, 3]) {
        await scrollTo(0);
        if (count === 3) for (const name of names.slice(0, 2)) await pin(...name);
        for (const top of [0, 50, 42, 90]) {
          await scrollTo(top + missing);
          await pin("invoice(order30)", "invoice");
          assert.equal(await panels.count(), count);
          assert.equal(await shown(), 8, JSON.stringify({ width, count, top }));
          assert.ok(await panels.last().getAttribute("data-arrow"));
          await away();
          const [before, next, after] = await panels.last().evaluate(async (panel) => {
            const code = document.querySelector(".code");
            const frame = () => new Promise(requestAnimationFrame);
            const sample = () => ({
              y: panel.getBoundingClientRect().top,
              top: code.scrollTop,
              height: code.clientHeight,
            });
            await frame();
            const start = sample();
            await frame();
            const idle = sample();
            code.scrollTop += 30;
            await frame();
            await frame();
            return [start, idle, sample()];
          });
          // A long line in the overscan must not toggle the scrollbar at rest.
          assert.equal(before.height, next.height, JSON.stringify({ before, next }));
          assert.equal(after.top - before.top, 30);
          assert.ok(Math.abs(before.y - after.y - 30) < 1, JSON.stringify({ before, after }));
          assert.equal(await shown(), 8, JSON.stringify({ width, count, top, moved: true }));
          await press("Escape");
        }
        for (let n = 1; n < count; n++) await press("Escape");
      }
    }
    await resize(1440, 900);
    // Keep the first request in flight. Eviction must cancel it without
    // disturbing a newer list or leaving a late answer to reopen the old one.
    await file.evaluate((el) => {
      el.scrollTop = 0;
    });
    await frames(page);
    const path = "**/owner/navigation";
    const held = (r) =>
      r.url().endsWith("/owner/navigation") &&
      r.postDataJSON().line === 6 &&
      r.postDataJSON().action === "references";
    const hold = (route) => (held(route.request()) ? undefined : route.continue());
    await page.route(path, hold);
    try {
      await point(page, ...names[0]);
      await press("w");
      await panels.getByText("Finding uses…").waitFor();
      await pin("items.deduct", "deduct", "g");
      await pin("items.levy", "levy", "g");
      assert.equal(await panels.count(), 3);
      await Promise.all([
        page.waitForEvent("requestfailed", held),
        pin("function invoice", "invoice"),
      ]);
      assert.equal(await panels.count(), 3);
      assert.deepEqual(await panels.locator(".candidateHeading code").allTextContents(), [
        "deduct",
        "levy",
      ]);
      assert.deepEqual(await labels(), ["Where used · invoice · head"]);
    } finally {
      await page.unroute(path, hold);
    }
    assert.equal(await shown(), 8);
    await away();
    await pinSettings(page, 2, 4);
    await panels.nth(2).waitFor({ state: "detached" });
    assert.equal(await shown(), 4);
    assert.deepEqual(await panels.locator(".candidateHeading code").allTextContents(), ["levy"]);
    await pinSettings(page, 3, 8);
    await press("Escape");
    await scrollTo(offset);
    await pin(...names[0]);
    const row = panels.locator(".candidateRow").first();
    const pathName = await row.locator(".candidatePath bdi").textContent();
    await rowKeys(
      page,
      row,
      /head · line 2/,
      page.locator(`.code[aria-label="${pathName}"] .row.active`),
    );
    assert.equal(await panels.locator(".candidateRow.chosen").count(), 1);
    assert.equal(await panels.locator(".chosen").count(), 1);
    await away();
    await press("Escape");
    await press("Escape");
    if (!window) await fixedLists(page, review);
  } finally {
    await resize(...(window ? original : [original.width, original.height]));
  }
}

export async function peekNames(page, review) {
  const press = (key) => page.keyboard.press(key);
  const code = page.locator(".code");
  const peek = page.locator(".peek");
  const panel = page.locator(".navigationResults");
  const word = async (line, name) => {
    const row = peek.locator(".excerpt [data-line] > code").filter({ hasText: line });
    await row.waitFor();
    return textBox(row, name);
  };
  const center = (box) => [(box.left + box.right) / 2, box.y];
  const aimed = async (line, name) => {
    await panel.locator(".results button").first().waitFor();
    await frames(page);
    const box = await word(line, name);
    const r = await panel.boundingBox();
    const [side, tip] = await panel.evaluate((el) => [
      el.dataset.arrow,
      parseFloat(el.style.getPropertyValue("--tip")),
    ]);
    const x = r.x + tip;
    assert.ok(
      side === "left"
        ? r.x > box.right && Math.abs(r.y + tip - box.y) < 9
        : side &&
            x >= box.left &&
            x <= box.right &&
            (side === "down" ? r.y + r.height < box.y : r.y > box.y),
      JSON.stringify({ side, r, box, tip }),
    );
    return [r.x - box.left, r.y - box.y];
  };
  await page.goto(review.items[0].url);
  await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
  await point(page, "twice(local)", "twice");
  await press("v");
  const same = await word("twice(local)", "local");
  await page.mouse.click(...center(same));
  assert.equal(await page.evaluate(() => String(getSelection())), "local");
  await page.mouse.move(...center(await word("function twice", "twice")));
  await press("w");
  await aimed("twice(local)", "local");
  assert.match(await panel.textContent(), /Where used · local/);
  await press("Escape");
  await panel.waitFor({ state: "hidden" });
  await press("g");
  await code.locator(".row.active").filter({ hasText: "const local" }).waitFor();
  await peek.waitFor({ state: "hidden" });

  await press("Control+p");
  await page.getByRole("combobox", { name: "Find a file" }).fill("print.ts");
  await page.locator(".finder .option").filter({ hasText: "print.ts" }).first().click();
  await page.locator('.code[aria-label="print.ts"] .source').first().waitFor();
  if (!(await page.locator(".code.split").count())) await press("s");
  await page.locator(".code.split").waitFor();
  await point(page, "receipt(order)", "receipt", "base");
  await press("v");
  // Keep the excerpt scrollable even on a very tall display.
  await peek.locator(".excerpt").evaluate((el) => {
    el.style.maxHeight = "10rem";
  });
  await frames(page);
  const line = "subtotal(order.net)";
  const box = await word(line, "subtotal");
  // With nothing selected, a command for a line takes the one pointed at here.
  await page.mouse.move(...center(box));
  await press("c");
  const comment = page.locator(".blurb");
  await comment.locator(".blurbTitle b").getByText("receipt.ts · base line 4").waitFor();
  await press("Escape");
  await comment.waitFor({ state: "detached" });
  const editor = "**/owner/open_editor";
  await page.route(editor, (route) => route.fulfill({ body: "" }));
  await routesApply(page);
  await editorReady(page);
  const edited = page.waitForRequest(editor);
  await press("o");
  const { path: file, line: row4 } = (await edited).postDataJSON();
  assert.deepEqual([file, row4], ["receipt.ts", 4]);
  await page.unroute(editor);
  const selection = () => page.evaluate(() => String(getSelection()));
  await page.mouse.move(box.left + 1, box.y);
  await page.mouse.down();
  await page.mouse.move((box.left + box.right) / 2, box.y, { steps: 5 });
  await page.mouse.up();
  assert.equal(await selection(), "subt");
  await page.evaluate(() => {
    document.addEventListener("contextmenu", (e) => {
      document.body.dataset.menu = e.defaultPrevented ? "taken" : "native";
      e.preventDefault();
    });
    navigator.clipboard.write = async ([item]) => {
      window.copied = await (await item.getType("text/plain")).text();
    };
  });
  await page.mouse.click(...center(box), { button: "right" });
  assert.equal(await page.locator("body").getAttribute("data-menu"), "native");
  assert.equal(await selection(), "subt");
  await press("l");
  await page.waitForFunction(() => window.copied?.includes("receipt.ts:4"));
  await page.mouse.click(...center(box));
  assert.equal(await panel.count(), 0);
  assert.equal(await code.getAttribute("aria-label"), "print.ts");
  const request = page.waitForRequest(
    (r) => r.url().endsWith("/owner/navigation") && r.postDataJSON().action === "references",
  );
  await press("w");
  const { path, side, line: row, column } = (await request).postDataJSON();
  assert.deepEqual(
    [path, side, row, column],
    ["receipt.ts", "base", 4, [..."  /* 🍐 */ const amount = "].length + 1],
  );
  // The list scrolls with the excerpt, out of view and back.
  const at = await aimed(line, "subtotal");
  for (const to of [
    [60, 22],
    [0, 140],
    [500, 22],
    [0, 0],
  ]) {
    await peek.locator(".excerpt").evaluate((el, to) => el.scrollTo(...to), to);
    await frames(page);
    const now = await aimed(line, "subtotal");
    assert.ok(
      now.every((v, i) => Math.abs(v - at[i]) < 1),
      JSON.stringify({ to, at, now }),
    );
  }
  await press("Escape");
  await panel.waitFor({ state: "hidden" });
  await page.mouse.click(...center(await word("order.deduct", "deduct")));
  await press("g");
  await aimed("order.deduct", "deduct");
  assert.equal(await panel.locator(".candidateRow").count(), 2);
  // Over the list, a key belongs to it and not to the excerpt around it.
  await panel.locator(".candidateHeading").hover();
  await press("w");
  await panel.getByText(/Where used · deduct/).waitFor();
  await press("Escape");
  await panel.waitFor({ state: "hidden" });
  await page.mouse.move(...center(await word("order.deduct", "deduct")));
  await press("g");
  await aimed("order.deduct", "deduct");
  await press("Escape");
  await panel.waitFor({ state: "hidden" });
  // Showing the last list whole may have scrolled this line out of view.
  await peek.locator(".excerpt").evaluate((el) => el.scrollTo(0, 0));
  await frames(page);
  await page.mouse.click(...center(await word(line, "subtotal")));
  await press("w");
  await aimed(line, "subtotal");
  await press("Escape");
  await panel.waitFor({ state: "hidden" });
  await press("g");
  await page
    .locator('.code[aria-label="receipt.ts"] .row.active[data-active=base]')
    .filter({ hasText: "function subtotal" })
    .waitFor();
  await restingPointer(page, review);
  await peekLists(page, review);
}

// A pointer that Peek opened under does not take the keys for a line until it
// moves there. They stay with the line that the reader is on.
async function restingPointer(page, review) {
  const press = (key) => page.keyboard.press(key);
  const peek = page.locator(".peek");
  const code = page.locator('.code[aria-label="counts.ts"]');
  await page.goto(review.items[0].url);
  await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
  await press("Control+p");
  await page.getByRole("combobox", { name: "Find a file" }).fill("counts.ts");
  await page.locator(".finder .option").filter({ hasText: "counts.ts" }).first().click();
  await code.locator(".source").first().waitFor();
  await page.evaluate(() => {
    navigator.clipboard.write = async ([item]) => {
      window.copied = await (await item.getType("text/plain")).text();
    };
  });
  const editor = "**/owner/open_editor";
  await page.route(editor, (route) => route.fulfill({ body: "" }));
  await routesApply(page);
  // The line that each key acts on.
  const targets = async () => {
    const lines = [];
    for (const key of ["c", "p"]) {
      await press(key);
      const title = await page.locator(".blurbTitle b").textContent();
      lines.push(/^counts\.ts · head line (\d+)/.exec(title)?.[1]);
      await press("Escape");
      await page.locator(".blurb").waitFor({ state: "detached" });
    }
    await editorReady(page);
    const edited = page.waitForRequest(editor);
    await press("o");
    lines.push(String((await edited).postDataJSON().line));
    await page.evaluate(() => {
      window.copied = undefined;
    });
    await press("l");
    await page.waitForFunction(() => window.copied);
    lines.push(/counts\.ts:(\d+) @/.exec(await page.evaluate(() => window.copied))?.[1]);
    return lines;
  };
  const all = (line) => Array(4).fill(line);
  const active = () => code.locator(".row.active [data-side=head] .number").first().textContent();
  // Low in the pane, where Peek will be.
  const box = await code.boundingBox();
  const x = await code.evaluate(
    (el) =>
      el.querySelector("#row-1 [data-side=head] .source, #row-1 .source").getBoundingClientRect()
        .left + 30,
  );
  const y = box.y + box.height * 0.9;
  const under = (at = x) =>
    page.evaluate(
      ([x, y]) => document.elementFromPoint(x, y)?.closest(".peek [data-line]")?.dataset.line,
      [at, y],
    );
  const open = async () => {
    await press("v");
    await peek.waitFor();
    await frames(page);
    assert.ok(await under(), "Peek is not under the pointer");
  };
  const toEnd = async () => {
    await press("End");
    await press("ArrowUp");
    await code.locator(".row.active").filter({ hasText: "countCalls(1199)" }).waitFor();
  };
  for (const start of ["click", "arrow keys"]) {
    await page.mouse.move(x, y);
    if (start === "click") await page.mouse.click(x, y);
    else {
      await toEnd();
    }
    await frames(page);
    const line = await active();
    await open();
    assert.notEqual(await under(), line);
    assert.deepEqual(await targets(), all(line), `${start}, then a resting pointer`);
    await page.mouse.move(x + 3, y);
    if (start === "click") {
      // A clicked name keeps the keys while it is in view, and Peek leaves it there.
      assert.deepEqual(await targets(), all(line), "a clicked name beside Peek");
      await code.evaluate((el) => el.scrollBy(0, -el.clientHeight));
      await frames(page);
    }
    assert.deepEqual(await targets(), all(await under()), `${start}, then a moved pointer`);
    // Scrolling Peek brings another line to a pointer that is used there.
    const before = await under();
    await page.mouse.wheel(0, 60);
    await page.waitForFunction(
      ([x, y, before]) =>
        document.elementFromPoint(x, y)?.closest(".peek [data-line]")?.dataset.line !== before,
      [x, y, before],
    );
    await frames(page);
    assert.deepEqual(await targets(), all(await under()), `${start}, then a scrolled Peek`);
    // New content comes under a resting pointer as well.
    const shown = await peek.elementHandle();
    const call = peek.locator(`[data-line="${await under()}"] > code`);
    const name = await textBox(call, "countCalls");
    await page.mouse.move((name.left + name.right) / 2, name.y);
    await press("v");
    await shown.waitForElementState("hidden");
    await peek.waitFor();
    await frames(page);
    assert.ok(await under());
    assert.deepEqual(await targets(), all(line), `${start}, then a second Peek`);
    // The keyboard goes back to the reader until the pointer moves again.
    await page.mouse.move(x, y);
    await toEnd();
    assert.deepEqual(await targets(), all(await active()), `${start}, then the keys`);
    await press("Escape");
    await peek.waitFor({ state: "hidden" });
  }
  // A press counts as well, without a move before it.
  const { width } = await code.boundingBox();
  await page.mouse.move(x + width / 2, y);
  await toEnd();
  await open();
  await page.mouse.down();
  await page.mouse.up();
  assert.deepEqual(await targets(), all(await under(x + width / 2)), "a press at rest");
  await press("Escape");
  await peek.waitFor({ state: "hidden" });
  await page.unroute(editor);

  // A list goes on with its own name when that is scrolled away.
  await press("Home");
  await point(page, "countCalls(1)", "countCalls");
  await press("w");
  const panel = page.locator(".usagePanel");
  await panel.locator(".results button").first().waitFor();
  // The reader has gone to another line since.
  await moveToName(page, "countCalls(2)", "countCalls", "head");
  await page.mouse.move(8, 8);
  await code.evaluate((el) => {
    // Not so far that its line is no longer loaded.
    el.scrollTop = 60 * Number.parseFloat(getComputedStyle(el).lineHeight);
  });
  await frames(page);
  const asked = page.waitForRequest(
    (r) => r.url().endsWith("/owner/navigation") && r.postDataJSON().action === "references",
  );
  await press("w");
  assert.equal((await asked).postDataJSON().line, 2);
  await press("Escape");
}

async function peekLists(page, review) {
  const press = (key) => page.keyboard.press(key);
  const peek = page.locator(".peek");
  const panels = page.locator(".navigationResults");
  const away = () => page.mouse.move(8, 8);
  const row = panels.last().locator(".results button").first();
  const ready = () => row.waitFor();
  const open = async (path) => {
    await page.goto(review.items[0].url);
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
    if (path !== "main.ts") {
      await press("Control+p");
      await page.getByRole("combobox", { name: "Find a file" }).fill(path);
      await page.locator(".finder .option").filter({ hasText: path }).first().click();
      await page.locator(`.code[aria-label="${path}"] .source`).first().waitFor();
    }
    if (!(await page.locator(".code.split").count())) await press("s");
    await page.locator(".code.split").waitFor();
  };
  const read = async (ref) => {
    const at = page.getByRole("button", { name: "At", exact: true });
    await at.click();
    const search = page.getByLabel("Search branches, tags or commits");
    await search.fill(ref);
    await search.press("Enter");
    await at.filter({ hasText: ref }).waitFor();
  };
  const recall = async (name, index = 0) => {
    const select = panels.last().getByLabel("Earlier lists");
    const value = await select
      .locator("option")
      .filter({ hasText: name })
      .nth(index)
      .getAttribute("value");
    await select.selectOption(value);
    await ready();
    await frames(page);
  };
  const firstRow = async () => {
    await row.hover();
    await press("v");
    await peek.waitFor();
  };
  const inPeek = async (line, name) => {
    const row = peek.locator(".excerpt [data-line] > code").filter({ hasText: line });
    await row.waitFor();
    const box = await textBox(row, name);
    await page.mouse.move((box.left + box.right) / 2, box.y);
    return box;
  };
  const uses = async (line, name) => {
    await moveToName(page, line, name, "head");
    await frames(page);
    await press("w");
    await ready();
  };

  // A recalled Peek list keeps the comparison it came from, even at identical coordinates.
  await open("contrast.ts");
  await uses("const cost", "unitPrice");
  await firstRow();
  await inPeek("const sum", "unitPrice");
  await press("w");
  await ready();
  await away();
  for (let i = 0; i < 3; i++) await press("Escape");
  await read("earlier");
  await uses("const cost = order.itemPrice", "itemPrice");
  await firstRow();
  await inPeek("const sum", "itemPrice");
  await recall("unitPrice", 1);
  assert.equal(await panels.last().getAttribute("data-arrow"), "");
  await panels.last().locator(".locationHeader strong").hover();
  const request = page.waitForRequest(
    (r) => r.url().endsWith("/owner/navigation") && r.postDataJSON().action === "references",
  );
  await press("w");
  const sent = (await request).postDataJSON();
  assert.equal(sent.exploration_id, undefined);
  assert.equal(sent.revision, 1);
  assert.equal(sent.line, 2);
  await ready();
  assert.match(await panels.last().locator("strong").textContent(), /unitPrice/);

  // A first page from another snapshot cannot use this reader’s cached source lines.
  await open("main.ts");
  await page.evaluate(() => {
    navigator.clipboard.write = async ([item]) => {
      window.copied = await (await item.getType("text/plain")).text();
    };
  });
  const copied = async () => {
    await page.evaluate(() => {
      window.copied = undefined;
    });
    await press("l");
    await page.waitForFunction(() => window.copied);
    return page.evaluate(() => window.copied);
  };
  await change(page, "viewer.reference_format", "with_text");
  await uses("math.compute", "compute");
  await moveToName(page, "math.compute", "compute", "head");
  const source = await copied();
  assert.match(source, /main\.ts:5 @ .*local \+ 2/s);
  await away();
  await press("Escape");
  await read("earlier");
  await uses("local + 1", "compute");
  await recall("compute");
  await firstRow();
  await inPeek("local + 2", "compute");
  // A line here is copied and commented on where it comes from.
  assert.equal(await copied(), source);
  await change(page, "viewer.reference_format", "location");
  const field = page.locator(".blurb textarea");
  const write = async (text) => {
    await press("c");
    const found = await field.inputValue();
    await field.fill(text);
    await press("Escape");
    await field.waitFor({ state: "detached" });
    return found;
  };
  // A draft on the line with this number in the reader is about other code.
  await moveToName(page, "local + 1", "compute", "head");
  assert.equal(await write("Why one?"), "");
  await page.locator(".code .marker.draft").waitFor();
  await inPeek("local + 2", "compute");
  assert.equal(await write("Why two?"), "");
  await page.locator(".feedbackButton").filter({ hasText: "1 outdated draft" }).waitFor();
  // Each is found again on its own code, also after the page has been loaded again.
  await page.reload();
  await page.getByRole("button", { name: "Submitted", exact: true }).click();
  const draft = (text) => page.locator(`.code .marker.draft[aria-label*="${text}"]`);
  // The first is marked only here, not on the page that goes. Then the server
  // says where the one from the other comparison is.
  const texts = ["Why two?", "Why one?"];
  for (const text of texts) await draft(text).waitFor();
  for (const text of texts) assert.equal(await draft(text).count(), 1);
  await uses("local + 2", "compute");
  await away();
  await press("Escape");
  await read("earlier");
  await uses("local + 1", "compute");
  await recall("compute");
  await firstRow();
  await inPeek("local + 2", "compute");
  assert.equal(await write("Why two?"), "Why two?");
  await moveToName(page, "local + 1", "compute", "head");
  assert.equal(await write(""), "Why one?");
  await inPeek("local + 2", "compute");
  await press("c");
  const post = "**/owner/comment";
  await page.route(post, (route) => route.abort());
  await routesApply(page);
  const posted = page.waitForRequest(post);
  await press("Control+Enter");
  const { revision, exploration_id, anchor } = (await posted).postDataJSON();
  assert.deepEqual(
    [revision, exploration_id, anchor],
    [1, undefined, { path: "main.ts", side: "head", lines: [5, 5] }],
  );
  await page.unroute(post);
  await field.fill("");
  await press("Escape");
  await field.waitFor({ state: "detached" });
  await inPeek("local + 2", "compute");
  await press("w");
  await ready();
  assert.match(await row.textContent(), /compute/);
  assert.doesNotMatch(await row.textContent(), /local \+ 1/);
  // The same name in two snapshots and in Peek has three distinct pins.
  assert.equal(await panels.count(), 3);
  // Of two quick changes of the limit the last one counts, whichever answer
  // comes first.
  const settings = "**/owner/find_settings";
  const reads = (request) => request.postDataJSON().keys?.includes("viewer.pin_limit");
  const [read1, late, arrived] = Array.from({ length: 3 }, () => Promise.withResolvers());
  let first = true;
  await page.route(settings, async (route) => {
    if (!reads(route.request()) || !first) return route.continue();
    first = false;
    const response = await route.fetch();
    read1.resolve();
    await late.promise;
    // The reader can have cancelled it.
    await route.fulfill({ response }).catch(() => {});
    arrived.resolve();
  });
  await change(page, "viewer.pin_limit", 1);
  await read1.promise;
  const read3 = page.waitForResponse(
    (r) => r.url().endsWith("/owner/find_settings") && reads(r.request()),
  );
  await change(page, "viewer.pin_limit", 3);
  await (await read3).finished();
  late.resolve();
  await arrived.promise;
  await page.unroute(settings);
  await frames(page);
  assert.equal(await panels.count(), 3);

  // Over a list, w shows the uses of its name, also when the reader has another
  // file or comparison open. The same commit can be another exploration the next
  // time: "main" is sent as typed until the branches have arrived.
  const definitions = async () => {
    await open("main.ts");
    const explored = page.waitForResponse("**/owner/explore");
    await read("main");
    const { exploration_id } = await (await explored).json();
    await point(page, "obj.find", "find");
    await press("g");
    await ready();
    return ["main.ts", 6, exploration_id];
  };
  const usesOfList = async () => {
    await panels.last().locator(".candidateHeading").hover();
    const asked = page.waitForRequest(
      (r) => r.url().endsWith("/owner/navigation") && r.postDataJSON().action === "references",
    );
    await press("w");
    const { path, line, exploration_id } = (await asked).postDataJSON();
    await panels
      .last()
      .getByText(/Where used · find/)
      .waitFor();
    return [path, line, exploration_id];
  };
  let from = await definitions();
  await row.click();
  await page.locator('.code[aria-label="extra.ts"] .source').first().waitFor();
  await frames(page);
  assert.deepEqual(await usesOfList(), from);
  from = await definitions();
  await away();
  await press("Escape");
  await read("earlier");
  await uses("math.compute", "compute");
  await recall("Definitions · find");
  assert.deepEqual(await usesOfList(), from);

  // A sideways swipe over the results leaves the code where it is.
  await open("receipt.ts");
  await uses("subtotal(order.net)", "subtotal");
  const across = () =>
    page.locator(".code .row .ink").evaluateAll((all) => all.some((el) => el.style.transform));
  await row.hover();
  await page.mouse.wheel(75, 2);
  await frames(page);
  assert.equal(await across(), false);
  await moveToName(page, "function subtotal", "function", "head");
  await page.mouse.wheel(75, 2);
  await frames(page);
  assert.ok(await across());

  // A replacement Peek reuses the origin but mounts a new scrollable excerpt.
  await open("print.ts");
  await point(page, "receipt(order)", "receipt", "base");
  await press("v");
  const call = () => inPeek("subtotal(order.net)", "subtotal");
  await call();
  await press("w");
  await ready();
  const old = await peek.elementHandle();
  await call();
  await press("v");
  await old.waitForElementState("hidden");
  await frames(page);
  assert.ok(await panels.getAttribute("data-arrow"));
  await call();
  await press("w");
  await ready();
  const excerpt = peek.locator(".excerpt");
  // Showing the list whole may have scrolled the excerpt.
  await excerpt.evaluate((el) => {
    el.style.maxHeight = "10rem";
    el.scrollTo(0, 0);
  });
  await frames(page);
  const boxes = async () => {
    const name = await call();
    await away();
    return {
      name,
      list: await panels.boundingBox(),
      excerpt: await excerpt.boundingBox(),
      offset: await excerpt.evaluate((el) => [el.scrollLeft, el.scrollTop]),
      peek: await peek.boundingBox(),
      code: await page.locator(".code").evaluate((el) => el.scrollTop),
    };
  };
  const before = await boxes();
  await excerpt.evaluate((el) => el.scrollTo(70, 15));
  await frames(page);
  const after = await boxes();
  const seen = JSON.stringify({ before, after });
  assert.ok(await panels.getAttribute("data-arrow"), seen);
  assert.ok(Math.abs(before.list.y - after.list.y - 15) < 1, seen);
  assert.ok(Math.abs(before.name.y - after.name.y - 15) < 1, seen);
  const moved = before.name.left - after.name.left;
  assert.ok(Math.abs(before.list.x - after.list.x - moved) < 1, seen);

  // The list under the pointer closes first, even with a list pinned inside Peek.
  await open("print.ts");
  await uses("receipt(order)", "receipt");
  await point(page, "receipt(order)", "receipt", "base");
  await press("v");
  await inPeek("subtotal(order.net)", "subtotal");
  await press("w");
  await ready();
  await panels.first().locator(".locationHeader strong").hover();
  await press("Escape");
  assert.equal(await peek.count(), 1);
  assert.equal(await panels.count(), 1);
  assert.match(await panels.locator("strong").textContent(), /subtotal/);
  await away();
  await press("Escape");
  assert.equal(await panels.count(), 0);
  assert.equal(await peek.count(), 1);
  await press("Escape");
  await peek.waitFor({ state: "hidden" });
}
