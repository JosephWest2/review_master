import assert from "node:assert/strict";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Finding a function, class or constant by its name, in all files and in the open one.
export async function findsSymbols(page, repo, agent) {
  const folder = join(repo, "named");
  mkdirSync(folder, { recursive: true });
  const store = "LIMIT = 3\n\n\nclass NamedStore:\n    def keep(self):\n        kept = 1\n";
  writeFileSync(join(folder, "store.py"), store);
  writeFileSync(join(folder, "other.py"), "class NamedStore:\n    pass\n");
  writeFileSync(join(folder, "words.txt"), "NamedStore\n");
  const items = ["words.txt", "other.py"].map((name) => ({ path: `named/${name}` }));
  const review = agent("submit", { repo, head: "WORKTREE", mode: "non_blocking", items });
  await page.goto(review.items[0].url);
  await page.locator('.code[aria-label="named/words.txt"] .source').first().waitFor();
  const field = page.getByRole("combobox", { name: "Find a symbol" });
  const rows = page.locator(".lookup .option");
  const says = (text) => page.locator(".lookup .hint").filter({ hasText: text }).waitFor();
  const press = (key) => page.keyboard.press(key);

  // A name that was not read yet is not said to be missing, and comes by itself.
  const early = { names: [], total: 0, pending: true, unread: 0, reads: true };
  const asked = "**/owner/symbols";
  await page.route(asked, (route) => route.fulfill({ json: early }), { times: 1 });
  await press("Control+o");
  await field.fill("keep namedst");
  await says("Still reading the project");
  await rows.first().waitFor();
  const found = await rows.allInnerTexts();
  assert.deepEqual(
    found.map((text) => text.split(/\s+/).join(" ")),
    ["NamedStore.keep method named/store.py:5"],
  );
  assert.equal(
    await rows
      .locator("mark")
      .allInnerTexts()
      .then((all) => all.join("|")),
    "NamedSt|keep",
  );

  // Enter is for what is typed, not for the rows of what was typed before, and waits
  // for the best of all files.
  const other = { name: "LIMITER", marks: [], kind: "class", path: "named/other.py" };
  const part = { ...early, names: [{ ...other, line: 1, columns: [7, 16] }], total: 1 };
  const { promise: held, resolve: free } = Promise.withResolvers();
  await page.route(asked, (route) => held.then(() => route.fulfill({ json: part })), { times: 1 });
  await field.fill("limit");
  await press("Enter");
  free();
  const code = page.locator('.code[aria-label="named/store.py"]');
  await code.locator(".source").first().waitFor();
  await page.locator("footer").getByText("line 1", { exact: false }).waitFor();
  await field.waitFor({ state: "detached" });

  // The open file in its order, and all files from there without closing the box.
  await press("Control+Shift+o");
  await rows.nth(2).waitFor();
  const names = await rows.locator(".cut:first-child").allInnerTexts();
  assert.deepEqual(names, ["LIMIT constant", "NamedStore class", "NamedStore.keep method"]);
  await field.fill("namedstore");
  await page.waitForFunction(() => document.querySelectorAll(".lookup .option").length === 2);
  await press("Control+o");
  await rows.filter({ hasText: "named/other.py:1" }).waitFor();
  assert.equal(await field.inputValue(), "namedstore");
  await field.fill("namedstorezz");
  await says("languages that the parser reads");
  await press("Escape");

  // The jump is in the history.
  await press("Alt+ArrowLeft");
  await page.locator('.code[aria-label="named/words.txt"]').waitFor();
  await press("Control+Shift+o");
  await says("does not read the names in this kind of file");
  await press("Escape");
  agent("withdraw", { review_id: review.review_id });
  rmSync(folder, { recursive: true });
}
