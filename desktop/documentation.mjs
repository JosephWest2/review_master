import assert from "node:assert/strict";

export const examples = [
  {
    path: "rates.rs",
    name: "discount",
    form: "pub fn discount(price: u32) -> u32 {",
    source: [
      "/// Apply a **member** discount to `price`.",
      "///",
      "/// # Examples",
      "/// ```rust",
      "/// assert_eq!(discount(20), 18);",
      "/// ```",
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
      "    /** Collect payment in {@code USD}.",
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
    form: "export function fee<T>(x: T,  n = 1) {",
    source: [
      "/** Estimate *shipping* for `x`.",
      " *",
      " * - Includes **tax**",
      " * - No handling fee",
      " * @param {number} [n=1] - pieces",
      " * @returns {number} total",
      " */",
      "export function fee<T>(x: T,  n = 1) {",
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
      "/** Show `title`.",
      " * @param {string} title - heading",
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
      "",
      "    Count every entry, even `None`.",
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
];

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
  for (const width of [1440, 560]) {
    await resize(width, 900);
    for (const [i, { path, name, form, call }] of examples.entries()) {
      await page.mouse.move(0, 0);
      await page.goto(review.items[i + 6].url);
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
      if (width === 560)
        assert.ok(await card.evaluate((el) => el.classList.contains("aboveSource")));
      if (name === "discount") {
        assert.equal(await docs.locator("p strong").textContent(), "member");
        assert.equal(await docs.locator("code").textContent(), "price");
        assert.equal(await docs.locator("pre").textContent(), "assert_eq!(discount(20), 18);");
        assert.equal(await docs.locator(".docHeading").textContent(), "Examples");
        if (width === 1440)
          assert.ok(await card.evaluate((el) => !el.classList.contains("aboveSource")));
      } else if (name === "charge") {
        assert.equal(await card.locator(".definitionPath strong").textContent(), "Order");
        assert.equal(await docs.locator("p code").textContent(), "USD");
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
        assert.equal(await code.locator(".t-string").textContent(), "'🍐'");
        assert.match(
          await docs.textContent(),
          /@unknown <img src=https:\/\/example.invalid> \[x\]\(url\)/,
        );
        assert.equal(await docs.locator("img, a").count(), 0);
        assert.match(await docs.locator("pre").textContent(), /^x+…$/);
      } else {
        assert.equal(await docs.locator("p").count(), 2);
        assert.equal(await docs.locator("ol li em").textContent(), "nothing");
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
