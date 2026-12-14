import assert from "node:assert/strict";

export function printer(version) {
  return [
    "class Printer {",
    `  /** Prints label ${version}. */`,
    `  printLabel() { return ${version}; }`,
    "}",
    "const printer = new Printer();",
    "printer.printLabel();",
    "function print(p: Printer, other: any) {",
    "  p.printLabel();",
    "  other.printLabel();",
    "}",
    "new Printer().printLabel();",
    "",
  ].join("\n");
}

// The call lines are identical on the two sides. Only the declaration differs.
export async function methodCards(page, point, comparison) {
  const file = (name) => page.locator(`.file[data-path="${name}"]`);
  await file("printer.ts").click();
  await page.locator('.code[aria-label="printer.ts"] .source').first().waitFor();
  const card = page.locator(".signature");
  const requests = [];
  const listen = (request) => {
    if (/\/(file_rows|navigation|file_tree)$/.test(request.url())) requests.push(request.url());
  };
  const show = async (call, side, version) => {
    await point(page, call, "printLabel", side);
    assert.equal(await card.locator("code").textContent(), `printLabel() { return ${version}; }`);
    assert.equal(await card.locator(".documentation").textContent(), `Prints label ${version}.`);
    assert.equal(await card.locator(".provenance").textContent(), "Scoped");
  };
  await show("printer.printLabel", "head", 2);
  page.on("request", listen);
  try {
    await point(page, "other.printLabel", "printLabel");
    assert.equal(await card.count(), 0);
    await show("new Printer().printLabel", "head", 2);
    await show("p.printLabel", "head", 2);
    await show("printer.printLabel", comparison ? "base" : "head", comparison ? 1 : 2);
    assert.deepEqual(requests, []);
    await page.keyboard.press("g");
    const side = comparison ? "base" : "head";
    await page
      .locator(".banner")
      .filter({ hasText: `Scoped · ${side} · line 3` })
      .waitFor();
    assert.ok(!requests.some((url) => url.endsWith("/navigation")));
  } finally {
    page.off("request", listen);
  }
  await page.goBack();
  await page.locator(".row.active .number").filter({ hasText: /^6$/ }).first().waitFor();
  await page.mouse.move(0, 0);
  await point(page, "printer.printLabel", "printLabel");
  await page.keyboard.press("w");
  await page.locator(".locations .provenance").filter({ hasText: "Syntactic uses" }).waitFor();
  assert.equal(await page.locator(".results button").count(), 4);
  await page.getByRole("button", { name: "Close locations" }).click();
  await point(page, "other.printLabel", "printLabel");
  await page.keyboard.press("g");
  await page.locator(".locations .provenance").filter({ hasText: "Best matches" }).waitFor();
  assert.equal(await page.locator(".results button").count(), 1);
  await page.getByRole("button", { name: "Close locations" }).click();
  if (comparison) {
    await page.locator(".itemLink").filter({ hasText: "main.ts" }).click();
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
  }
}
