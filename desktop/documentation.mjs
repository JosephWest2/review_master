import assert from "node:assert/strict";

const search =
  "public static CompletableFuture<Map<String, List<Optional<ConcurrentHashMap<String, String>>>>> search(int n) {";
const longer = `public Map<${"Optional<".repeat(17)}String${">".repeat(17)}, String> lookup(int n) {`;

export const examples = [
  {
    path: "rates.rs",
    name: "discount",
    form: "pub fn discount(price: u32) -> u32 {",
    source: [
      "/// Apply a **member** discount to `price`.",
      "///",
      "/// # Examples",
      "/// ```rust,no_run",
      "/// # use std::fs;",
      "/// assert_eq!(discount(20), 18);",
      "/// ````",
      "/// # Returns",
      "/// Discounted price.",
      "pub fn discount(price: u32) -> u32 {",
      "    price * 9 / 10",
      "}",
      "",
      "fn total() -> u32 {",
      "    discount(30)",
      "}",
    ],
    call: "discount(30)",
  },
  {
    path: "Order.java",
    name: "charge",
    form: "public int charge(int cents) {",
    source: [
      "class Order {",
      '    /** Collect payment in {@code USD}. Prefix "{@code {} &&}" and {@code {{x}, {y}}}.',
      "     * Incomplete {@code {x} *literal*.",
      "     * @param cents amount due",
      "     * @return remaining balance in {@code USD}",
      "     * @throws Error if declined",
      "     */",
      "    public int charge(int cents) {",
      "        return cents;",
      "    }",
      "    int pay() { return charge(35); }",
      "}",
    ],
    call: "return charge",
  },
  {
    path: "fees.ts",
    name: "fee",
    form: "export function fee<T>(x: T,  n = 1): number {",
    source: [
      "/** Estimate *shipping* for `x`.",
      " *",
      " * - Includes **tax**",
      " * - No handling fee",
      " * @param {number} [n=1] - pieces",
      " * @returns {number} total",
      " */",
      "export function fee<T>(x: T,  n = 1): number {",
      "  return n * 5;",
      "}",
      "fee('A');",
    ],
    call: "fee('A')",
  },
  {
    path: "report.js",
    name: "report",
    form: "function report(title = '🍐') {",
    source: [
      "/** Use `\"  \"` for indentation. *Match '*.js' or '*.ts'.*",
      ' * @param {string} [indent="  "] - indentation',
      " * @param {string[]} [tags=[]] - filter by tag",
      ' * @param [names=["a]", "b"]] - labels',
      " * @param [unfinished - literal",
      " * @unknown <img src=https://example.invalid> [x](url)",
      " * ```js",
      ` * ${"x".repeat(330)}`,
      " */",
      "function report(title = '🍐') {",
      "  return title;",
      "}",
      "report();",
    ],
    call: "report();",
  },
  {
    path: "sizes.py",
    name: "size",
    form: "def size(items: list) -> int:",
    source: [
      "def size(items: list) -> int:",
      '    """Count the **items**.',
      '    Find "*.py" or "*.pyi". Match {**/*.txt,**/*.png}.',
      "",
      "    Count every entry, even `None`.",
      "    Call __init__ before reading __dict__.",
      "    [source](https://example.invalid/__init__.py)",
      "    *Use `*.rs` and `*.py`.*",
      "    [glob](dir/**/file) **Keep ``a`*b``**.",
      "",
      "    1. Keep duplicates",
      "    2. Skip *nothing*",
      '    """',
      "    return len(items)",
      "",
      "size([])",
    ],
    call: "size([])",
  },
  {
    path: "reset.c",
    name: "reset",
    form: "static void reset(int *p) {",
    source: [
      "/** Set to zero.",
      "~~~~c example",
      "~~~",
      "```",
      "  *p = 0;",
      "~~~~~",
      "After.",
      "*/",
      "static void reset(int *p) {",
      "  *p = 0;",
      "}",
      "void run(int *p) { reset(p); }",
    ],
    call: "reset(p)",
  },
  {
    path: "cost-of-delivery-and-international-handling.php",
    name: "cost",
    form: "function cost($n) {",
    source: [
      "<?php",
      "/** Price.",
      " * @param int $n amount",
      " * @param array<string, int> $tags keys",
      " */",
      "function cost($n) {",
      "  return $n;",
      "}",
      "cost(1);",
    ],
    call: "cost(1)",
  },
  ...[
    ["search", search],
    ["lookup", longer],
  ].map(([name, form]) => ({
    path: `${name}.java`,
    name,
    form,
    source: [
      "class Catalog {",
      `    void run() { ${name}(3); }`,
      // Keep the long declaration outside the visible rows so the side card fits.
      ...Array(80).fill(""),
      "    /** Find entries. */",
      `    ${form}`,
      "        return null;",
      "    }",
      "}",
    ],
    call: `${name}(3)`,
  })),
];

// A window can receive real pointer movement without taking keyboard focus.
// Model that condition in both readers, including under headless Chrome.
async function pointerPreviews(page, review, point, resize) {
  await page.mouse.move(0, 0);
  await page.goto(review.items[0].url);
  const card = page.locator(".signature");
  await point(page, "math.compute", "compute");
  await card.locator(".documentation").waitFor();
  const modifier = process.platform === "darwin" ? "Meta" : "Control";
  await page.keyboard.down(modifier);
  try {
    assert.equal(await card.isVisible(), true, "holding the follow modifier hid the preview");
  } finally {
    await page.keyboard.up(modifier);
  }
  await page.evaluate(() => {
    window.dispatchEvent(new FocusEvent("blur"));
    Object.defineProperty(document, "hasFocus", { configurable: true, value: () => false });
  });
  try {
    assert.equal(await card.count(), 0);
    assert.equal(await page.evaluate(() => CSS.highlights.has("follow")), false);
    await point(page, "obj.pick", "pick");
    assert.equal(await card.locator(".candidateRow:visible").count(), 5);
    assert.match(await card.textContent(), /Showing 5 of 7/);
    await point(page, "math.compute", "compute");
    assert.equal(await card.locator(".documentation").textContent(), "Adds 2 to <value> 🍐");
  } finally {
    await page.evaluate(() => {
      delete document.hasFocus;
      window.dispatchEvent(new FocusEvent("focus"));
    });
  }
  await page.keyboard.press("v");
  await page.locator(".secondPane .row").first().waitFor();
  await point(page, "obj.find", "find");
  assert.equal(await card.locator(".candidateRow:visible").count(), 2);
  assert.ok(
    await card.evaluate((el) => {
      const [card, pane] = [el, document.querySelector(".secondPane")].map((el) =>
        el.getBoundingClientRect(),
      );
      return card.bottom <= pane.top || card.right <= pane.left;
    }),
    "hover covered the second pane",
  );
  await page.keyboard.press("q");
  await point(page, "obj.pick", "pick");
  await page.keyboard.down(modifier);
  try {
    await page.mouse.down();
    await page.mouse.up();
  } finally {
    await page.keyboard.up(modifier);
  }
  const choices = page.locator(".locations.definitionPanel .results button.candidateRow");
  await choices.first().waitFor();
  assert.equal(await choices.count(), 7);
  assert.equal(await card.count(), 0, "the preview stayed over the full candidate list");
  await page.keyboard.press("Escape");
  // Choices need less width than a signature. With room beside the name for
  // the one but not the other, the card still stays inside the code pane.
  const room = () =>
    card.evaluate((el) => {
      const code = document.querySelector(".code");
      const right = code.getBoundingClientRect().left + code.clientWidth - 8;
      return {
        room: right - el.getBoundingClientRect().left,
        over: el.getBoundingClientRect().right - right,
      };
    });
  await point(page, "obj.pick", "pick");
  const wide = await room();
  try {
    await resize(1440 - Math.round(wide.room - 290), 900);
    await page.mouse.move(0, 0);
    await card.waitFor({ state: "hidden" });
    await point(page, "obj.pick", "pick");
    await card.locator(".candidateRow").first().waitFor();
    const narrow = await room();
    assert.ok(narrow.room > 260 && narrow.room < 320 && narrow.over <= 1, JSON.stringify(narrow));
  } finally {
    await resize(1440, 900);
  }
}

// The first poll of a page brings the state of the indexes. Links that were asked for
// before the page has followed it are asked for again. It has once it polls again.
export async function openAfterPoll(page) {
  const poll = (first) =>
    page.waitForRequest(
      (r) =>
        r.url().endsWith("/owner/events") && (r.postDataJSON().version === undefined) === first,
    );
  const followed = poll(true).then(() => poll(false));
  const open = async (route) => {
    await followed;
    await route.continue();
  };
  await page.route("**/owner/get_review", open, { times: 1 });
}

// Leave real candidate lists in a partial index, lose a refresh, then
// complete the shared lookup while Go is waiting on the same occurrence.
async function interruptedPreview(page, review, point) {
  const files = "**/owner/file_rows";
  const navigation = "**/owner/navigation";
  const release = Promise.withResolvers();
  const requests = [];
  const partial = async (route) => {
    const input = route.request().postDataJSON();
    if (input.path !== "main.ts" || !input.navigation) return route.continue();
    const response = await route.fetch();
    const [rows, tail] = (await response.text()).trim().split("\n");
    const links = JSON.parse(tail);
    links.head.pending = true;
    links.head.incomplete = true;
    return route.fulfill({ response, body: `${rows}\n${JSON.stringify(links)}\n` });
  };
  const interrupt = async (route) => {
    const { action, path, side } = route.request().postDataJSON();
    if (path !== "main.ts" || side !== "head") return route.continue();
    requests.push(action);
    if (requests.length === 1) return route.fulfill({ status: 503 });
    await release.promise;
    return route.continue();
  };
  // The answers have to come from a finished index, which counts all choices.
  await page.mouse.move(0, 0);
  await page.goto(review.items[0].url);
  await point(page, "obj.pick", "pick");
  await page.locator(".signature .candidateFoot [data-total]").waitFor();
  await page.route(files, partial);
  await page.route(navigation, interrupt);
  await openAfterPoll(page);
  try {
    await page.mouse.move(0, 0);
    await page.goto(review.items[0].url);
    const [x, y] = await point(page, "obj.pick", "pick");
    const card = page.locator(".signature");
    await card.filter({ hasText: "Searching snapshot" }).waitFor();
    const paths = await card.locator(".candidatePath bdi").allTextContents();
    assert.equal(paths.length, 5);
    const original = await card.elementHandle();
    await page.keyboard.press("g");
    await page.mouse.move(x - 9, y);
    const panel = page.locator(".locations.definitionPanel");
    const pending = panel.getByText("Partial results", { exact: true });
    await pending.waitFor();
    assert.ok(await panel.evaluate((el, preview) => el === preview, original));
    const results = panel.locator(".results button.candidateRow");
    const shown = await results.locator(".candidatePath bdi").allTextContents();
    assert.deepEqual(shown.slice(0, paths.length), paths);
    release.resolve();
    await pending.waitFor({ state: "hidden" });
    assert.equal(await results.count(), 7);
    assert.ok(await panel.evaluate((el, preview) => el === preview, original));
    const choices = await results.locator(".candidatePath bdi").allTextContents();
    assert.deepEqual(choices.slice(0, paths.length), paths);
    // The stream holds five of the seven; the pinned list fetches all.
    assert.deepEqual(requests, ["links", "links", "definition"]);
    await page.keyboard.press("Escape");
  } finally {
    release.resolve();
    await page.unroute(files, partial);
    await page.unroute(navigation, interrupt);
  }
}

// Let the source arrive, then hold the second record indefinitely.
export function stallFileLinks(page) {
  return page.addInitScript(() => {
    const fetch = window.fetch;
    window.fetch = async (url, options) => {
      const response = await fetch(url, options);
      if (url !== "/owner/file_rows") return response;
      const { path, navigation } = JSON.parse(options.body);
      if (path !== "main.ts" || !navigation) return response;
      const [rows] = (await response.text()).split("\n");
      return new Response(
        new ReadableStream({
          start(controller) {
            controller.enqueue(new TextEncoder().encode(`${rows}\n`));
            options.signal.addEventListener("abort", () => controller.close(), { once: true });
          },
        }),
      );
    };
  });
}

// The reader should recover the links on hover without waiting for Go.
async function stalledPreview(page, review, point) {
  const script = await stallFileLinks(page);
  const actions = [];
  const record = (request) => {
    if (request.url().endsWith("/owner/navigation")) {
      const { action, path, side } = request.postDataJSON();
      if (path === "main.ts" && side === "head") actions.push(action);
    }
  };
  page.on("request", record);
  try {
    await page.mouse.move(0, 0);
    await page.goto(review.items[0].url);
    await point(page, "obj.pick", "pick");
    await page.locator(".candidateCard").filter({ hasText: "Showing 5 of 7" }).waitFor();
    await page.keyboard.press("g");
    await page.locator(".locations.definitionPanel .results button.candidateRow").first().waitFor();
    // The card's five come from the recovered links; pinning fetches all seven.
    assert.deepEqual(actions, ["links", "definition"]);
    await page.keyboard.press("Escape");
  } finally {
    page.off("request", record);
    await script.dispose();
  }
}

// Exercise actual index answers and viewer styles in both installed readers.
export async function formattedExamples(page, review, resize, point) {
  const card = page.locator(".signature");
  const docs = card.locator(".documentation");
  const code = card.locator(".declaration");
  const requests = [];
  const listen = (req) => {
    const { origin, pathname } = new URL(req.url());
    if (
      origin !== new URL(page.url()).origin ||
      /\/assets\/|\/navigation$|\/file_rows$/.test(pathname)
    )
      requests.push(pathname);
  };
  for (const [width, height] of [
    [1440, 900],
    [560, 900],
    [420, 320],
  ]) {
    await resize(width, height);
    if (width === 1440) {
      await pointerPreviews(page, review, point, resize);
      await interruptedPreview(page, review, point);
      await stalledPreview(page, review, point);
    }
    for (const { path, name, form, call } of examples) {
      if (height === 320 && name !== "search" && name !== "lookup") continue;
      await page.mouse.move(0, 0);
      await page.goto(review.items.find((item) => item.path === path).url);
      const source = page.locator(`.code[aria-label="${path}"] [data-side=head] .source`);
      const line = source.filter({ hasText: call });
      await line.waitFor();
      const before = await line.boundingBox();
      await point(page, call, name);
      await card.waitFor();
      assert.deepEqual(await line.boundingBox(), before);
      assert.deepEqual(await code.allInnerTexts(), [form]);
      assert.equal(await code.textContent(), form);
      assert.equal(await code.locator(".t-function").first().textContent(), name);
      assert.ok(
        await card.evaluate((node) => {
          const box = node.getBoundingClientRect();
          const declaration = node.querySelector(".declaration").getBoundingClientRect();
          const symbol = node.querySelector(".t-function").getBoundingClientRect();
          const path = node.querySelector(".definitionPath").getBoundingClientRect();
          return (
            symbol.top >= Math.max(box.top, declaration.top) &&
            symbol.bottom <= Math.min(box.bottom, declaration.bottom) &&
            path.bottom <= box.bottom
          );
        }),
        `${name} clipped at ${width}px`,
      );
      assert.ok((await card.locator(".definitionPath").textContent()).includes(path));
      assert.equal(await card.locator(".provenance").textContent(), "Scoped");
      const color = (node) => node.first().evaluate((el) => getComputedStyle(el).color);
      const keyword = await color(code.locator(".t-keyword"));
      assert.equal(keyword, await color(source.locator(".t-keyword")));
      assert.notEqual(keyword, await color(code.locator(".t-function")));
      assert.notEqual(keyword, await color(code));
      assert.ok(
        await card.evaluate((el) => {
          const box = el.getBoundingClientRect();
          const name = CSS.highlights.get("follow").values().next().value.getBoundingClientRect();
          return (
            box.left >= 0 &&
            box.right <= innerWidth &&
            box.top >= 0 &&
            box.bottom <= innerHeight &&
            (box.right < name.left ||
              box.left > name.right ||
              box.bottom < name.top ||
              box.top > name.bottom) &&
            el.scrollWidth <= el.clientWidth + 1 &&
            getComputedStyle(el).pointerEvents === "none"
          );
        }),
      );
      if (width === 1440 && ["fee", "cost", "reset"].includes(name)) {
        // The declaration and path each need more than the compact width
        // in different examples. A short card should not fill the pane.
        const metrics = await card.evaluate((el) => {
          const declaration = el.querySelector(".declaration");
          const pane = CSS.highlights
            .get("follow")
            .values()
            .next()
            .value.startContainer.parentElement.closest(".cell");
          const box = el.getBoundingClientRect();
          return {
            beside: !el.classList.contains("aboveSource"),
            width: box.width,
            inside: box.right <= pane.getBoundingClientRect().right,
            singleLine:
              declaration.getBoundingClientRect().height <=
              parseFloat(getComputedStyle(declaration).lineHeight) + 1,
            fullPath: [...el.querySelectorAll(".definitionPath .cut")].every(
              (part) => part.scrollWidth <= part.clientWidth,
            ),
          };
        });
        assert.ok(metrics.beside && metrics.inside, JSON.stringify(metrics));
        assert.ok(metrics.singleLine && metrics.fullPath, JSON.stringify(metrics));
        if (name === "reset") assert.ok(metrics.width <= 320);
      }
      // A narrow reader keeps the card in the code: beside the name where
      // the lines leave room, otherwise above or below it.
      if (width === 560)
        assert.ok(
          await card.evaluate((el) => {
            const box = el.getBoundingClientRect();
            const view = document.querySelector(".code").getBoundingClientRect();
            return box.left >= view.left && box.right <= view.right + 1;
          }),
        );
      if (name === "discount") {
        assert.equal(await docs.locator("p strong").textContent(), "member");
        assert.equal(await docs.locator("code").textContent(), "price");
        assert.equal(
          await docs.locator("pre").textContent(),
          "# use std::fs;\nassert_eq!(discount(20), 18);",
        );
        assert.deepEqual(await docs.locator(".docHeading").allTextContents(), [
          "Examples",
          "Returns",
        ]);
        if (width === 1440)
          assert.ok(await card.evaluate((el) => !el.classList.contains("aboveSource")));
      } else if (name === "charge") {
        assert.equal(await card.locator(".definitionPath strong").textContent(), "Order");
        assert.deepEqual(await docs.locator("p code").allTextContents(), [
          "USD",
          "{} &&",
          "{{x}, {y}}",
        ]);
        assert.equal(
          await docs.locator("p").textContent(),
          'Collect payment in USD. Prefix "{} &&" and {{x}, {y}}. Incomplete {@code {x} *literal*.',
        );
        assert.equal(await docs.locator(".docTag").nth(1).locator("code").textContent(), "USD");
        assert.deepEqual(await docs.locator(".docTag").allInnerTexts(), [
          "Param cents — amount due",
          "Returns — remaining balance in USD",
          "Throws Error — if declined",
        ]);
      } else if (name === "fee") {
        assert.equal(await docs.locator("em").textContent(), "shipping");
        assert.deepEqual(await docs.locator("ul li").allInnerTexts(), [
          "Includes tax",
          "No handling fee",
        ]);
        assert.equal(
          await docs.locator(".docTag").first().textContent(),
          "Param [n=1] number — pieces",
        );
        assert.ok(await docs.evaluate((node) => node.scrollHeight <= node.clientHeight + 1));
      } else if (name === "report") {
        assert.equal(await docs.locator("em").textContent(), "Match '*.js' or '*.ts'.");
        // Check rendered text. The DOM keeps both spaces even if CSS collapses them.
        assert.deepEqual(await docs.locator("p code").allInnerTexts(), ['"  "']);
        assert.deepEqual(await docs.locator(".docTag").allInnerTexts(), [
          'Param [indent="  "] string — indentation',
          "Param [tags=[]] string[] — filter by tag",
          'Param [names=["a]", "b"]] — labels',
        ]);
        assert.equal(await docs.locator("p").nth(1).textContent(), "@param [unfinished - literal");
        assert.equal(await code.locator(".t-string").textContent(), "'🍐'");
        assert.match(
          await docs.textContent(),
          /@unknown <img src=https:\/\/example.invalid> \[x\]\(url\)/,
        );
        assert.equal(await docs.locator("img, a").count(), 0);
        assert.match(await docs.locator("pre").textContent(), /^x+…$/);
      } else if (name === "reset") {
        assert.equal(await docs.locator("pre").textContent(), "~~~\n```\n  *p = 0;");
        assert.equal(await docs.locator("p").last().textContent(), "After.");
      } else if (name === "cost") {
        assert.deepEqual(await docs.locator("p").allTextContents(), [
          "Price.",
          "@param int $n amount",
          "@param array<string, int> $tags keys",
        ]);
      } else if (name === "size") {
        assert.equal(await docs.locator("p").count(), 2);
        assert.equal(
          await docs.locator("p").first().textContent(),
          'Count the items. Find "*.py" or "*.pyi". Match {**/*.txt,**/*.png}.',
        );
        assert.equal(
          await docs.locator("p").last().textContent(),
          "Count every entry, even None. Call __init__ before reading __dict__. [source](https://example.invalid/__init__.py) Use *.rs and *.py. [glob](dir/**/file) Keep a`*b.",
        );
        assert.deepEqual(await docs.locator("em code").allTextContents(), ["*.rs", "*.py"]);
        assert.equal(await docs.locator("strong code").textContent(), "a`*b");
        assert.equal(await docs.locator("ol li em").textContent(), "nothing");
      } else {
        if (width === 1440)
          assert.ok(await card.evaluate((el) => !el.classList.contains("aboveSource")));
        assert.equal(await docs.textContent(), "Find entries.");
        assert.equal(await card.locator(".definitionPath strong").textContent(), "Catalog");
      }
      // After the first complete answer, leaving and returning uses the preload.
      page.on("request", listen);
      try {
        await page.mouse.move(0, 0);
        await card.waitFor({ state: "hidden" });
        await point(page, call, name);
        assert.equal(await code.textContent(), form);
        assert.deepEqual(requests, []);
      } finally {
        page.off("request", listen);
      }
    }
  }
}
