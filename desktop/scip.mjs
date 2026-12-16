import assert from "node:assert/strict";
import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { point } from "./navigation.mjs";

// Small wire fixture independent of the reader's decoder. The two identically
// named exports are deliberately impossible to distinguish from obj's type.
function number(n) {
  return n < 128 ? [n] : [(n % 128) + 128, ...number(Math.floor(n / 128))];
}
function field(tag, value) {
  if (typeof value === "number") return [tag * 8, ...number(value)];
  const bytes = typeof value === "string" ? Buffer.from(value) : value;
  return [tag * 8 + 2, ...number(bytes.length), ...bytes];
}
const file = (path, ...parts) => field(2, [...field(1, path), ...field(6, 2), ...parts.flat()]);
const occurrence = (line, start, end, symbol, definition = false) =>
  field(2, [...field(1, [line, start, end]), ...field(2, symbol), ...field(3, Number(definition))]);
const symbol = (id, name, form, help) => [
  ...field(1, id),
  ...field(6, name),
  ...field(7, field(5, form)),
  ...field(3, help),
];

function index(destination) {
  const id = "test npm example 1.0 find().";
  const remote = "test npm external 2.1 remote().";
  return Buffer.from([
    ...field(1, field(2, field(1, "example"))),
    ...file("main.ts", occurrence(5, 6, 10, id), occurrence(7, 0, 6, remote)),
    ...file(
      destination,
      occurrence(0, 16, 20, id, true),
      field(3, symbol(id, "find", "find(): Item", "Finds the **current** item.")),
    ),
    ...field(
      3,
      symbol(remote, "remote", "remote(): Promise<void>", "Sends work to another process."),
    ),
  ]);
}

export async function attachedNavigation(page, { repo, review }, cli, root) {
  const path = join(root, "navigation.scip");
  const run = (verb, ...args) => JSON.parse(cli("index", verb, ...args, "--repo", repo));
  const attach = (rev, file) => {
    writeFileSync(path, index(file));
    const result = run("attach", rev, path);
    rmSync(path);
    assert.equal(result.occurrences, 3);
    assert.equal(result.documents, 2);
    assert.equal(result.tool, "example");
  };
  const card = page.locator(".signature");
  const attached = page.locator("footer").filter({ hasText: /\bSCIP\b/ });
  const press = (key) => page.keyboard.press(key);
  const requests = [];
  const watch = (req) => {
    if (req.url().endsWith("/owner/navigation")) requests.push(req.postDataJSON().action);
  };
  await page.goto(review.items[0].url);
  await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
  if (!(await page.locator(".code.split").count())) await press("s");
  await page.locator(".code.split").waitFor();
  await point(page, "obj.find", "find");
  await card.locator(".candidateRow").first().waitFor();
  const top = () => page.locator(".code").evaluate((node) => node.scrollTop);
  const before = await top();
  page.on("request", watch);
  try {
    // Refresh a stationary pointer. Attaching just the head leaves base alone.
    attach("HEAD", "more.ts");
    await card.filter({ hasText: "more.ts · 1" }).waitFor();
    assert.match(await card.textContent(), /find\(\): Item/);
    assert.equal(await card.locator("strong").filter({ hasText: "current" }).count(), 1);
    await attached.waitFor();
    assert.equal(await card.locator(".provenance").textContent(), "Definition");
    assert.doesNotMatch(await card.textContent(), /\bSCIP\b/);
    assert.equal(await top(), before);
    await point(page, "obj.find", "find", "base");
    await card.locator(".candidateRow").first().waitFor();
    await attached.waitFor({ state: "hidden" });
    assert.equal(await card.locator(".candidateRow").count(), 2);
    attach("earlier", "extra.ts");
    await card.filter({ hasText: "extra.ts · 1" }).waitFor();
    await attached.waitFor();
    await press("v");
    await page
      .locator(".peek")
      .filter({ hasText: "base · line 1" })
      .filter({ hasText: "extra.ts" })
      .waitFor();
    assert.doesNotMatch(await page.locator(".peek").textContent(), /\bSCIP\b/);
    await press("Escape");
    await page.locator(".peek").waitFor({ state: "hidden" });
    await point(page, "remote()", "remote");
    await card.filter({ hasText: "Sends work to another process." }).waitFor();
    assert.equal(await card.locator(".provenance").textContent(), "External");
    assert.doesNotMatch(await card.textContent(), /\bSCIP\b/);
    const unrelated = await point(page, "obj.only", "only");
    await card.locator(".candidateRow").waitFor();
    await point(page, "obj.find", "find");
    await card.filter({ hasText: "more.ts · 1" }).waitFor();
    await press("w");
    const panel = page.locator(".usagePanel").filter({ hasText: /Where used.*find/ });
    const results = panel.locator(".results");
    await results.locator("button").first().waitFor();
    await page.mouse.move(...unrelated);
    await page.evaluate(
      () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))),
    );
    assert.equal(await page.locator(".locations:visible, .signature:visible").count(), 1);
    assert.equal(await panel.locator(".provenance").count(), 0);
    assert.doesNotMatch(await panel.textContent(), /\bSCIP\b/);
    await attached.waitFor();
    const uses = await results.locator("button").allTextContents();
    assert.equal(uses.length, 2);
    assert.match(uses[0], /Definition/);
    assert.match(uses[0], /export function find\(\)/);
    assert.match(uses[1], /obj\.find\(\)/);
    assert.deepEqual(await results.locator(".usageFile").allTextContents(), ["more.ts", "main.ts"]);
    // A filename heads its group. Only a line number precedes the excerpt.
    const gutters = await results.locator("button").evaluateAll((rows) =>
      rows.map((row) => {
        const box = row.getBoundingClientRect();
        const code = row.querySelector("code").getBoundingClientRect();
        return code.left - box.left;
      }),
    );
    assert.ok(
      gutters.every((gap) => gap > 0 && gap <= 64),
      JSON.stringify(gutters),
    );
    await press("F8");
    await page.locator('.code[aria-label="more.ts"] .row.active').waitFor();
    assert.match(await page.locator(".banner").textContent(), /^Where used · head · line 1\b/);
    await page.goBack();
    await page.locator('.code[aria-label="main.ts"] .row.active').waitFor();
    await page.getByRole("button", { name: "Close locations" }).click();
    await point(page, "obj.find", "find");
    await press("g");
    await page.locator('.code[aria-label="more.ts"] .row.active').waitFor();
    assert.match(await page.locator(".banner").textContent(), /^Definition · head · line 1\b/);
    assert.ok(!requests.includes("definition"), requests.join(","));
    await page.goBack();
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
    await point(page, "obj.find", "find");
    await card.filter({ hasText: "more.ts · 1" }).waitFor();
    run("detach", "HEAD");
    await card.locator(".candidateRow").first().waitFor();
    await attached.waitFor({ state: "hidden" });
    assert.equal(await card.locator(".candidateRow").count(), 2);
    await point(page, "obj.find", "find", "base");
    await card.filter({ hasText: "extra.ts · 1" }).waitFor();
    await attached.waitFor();
  } finally {
    page.off("request", watch);
    run("detach", "HEAD");
    run("detach", "earlier");
    rmSync(path, { force: true });
  }
}
