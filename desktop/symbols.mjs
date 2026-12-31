import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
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
  // The base has a function more.
  const git = (...args) => execFileSync("git", args, { cwd: repo });
  const who = ["-c", "user.name=Example", "-c", "user.email=example@example.invalid"];
  writeFileSync(join(folder, "other.py"), "class NamedStore:\n    pass\ndef named_gone(): pass\n");
  git("add", "named");
  git(...who, "commit", "-qm", "Before");
  writeFileSync(join(folder, "other.py"), "class NamedStore:\n    pass\n");
  const deep = join(folder, "a/directory/with/rather/a/long/path/to/it");
  mkdirSync(deep, { recursive: true });
  const long = "test_named_long_enough_to_cut_it";
  writeFileSync(join(deep, "test_of_the_store.py"), `def ${long}(): pass\n`);
  const items = ["words.txt", "other.py"].map((name) => ({ path: `named/${name}` }));
  const review = agent("submit", {
    repo,
    base: "HEAD",
    head: "WORKTREE",
    mode: "non_blocking",
    items,
  });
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
  const all = () => rows.locator(".cut:first-child").allInnerTexts();
  assert.deepEqual(await all(), ["LIMIT constant", "NamedStore class", "NamedStore.keep method"]);
  await field.fill("namedstore");
  await page.waitForFunction(() => document.querySelectorAll(".lookup .option").length === 2);
  await press("Control+o");
  await rows.filter({ hasText: "named/other.py:1" }).waitFor();
  assert.equal(await field.inputValue(), "namedstore");
  await field.fill("namedstorezz");
  await says("does not read every language");

  // Only the base has this one, and the row opens it there.
  await field.fill("named_gone");
  await rows.filter({ hasText: /named_gone.*removed/ }).click();
  await page.locator('.code[aria-label="named/other.py"]').waitFor();
  await page.locator("footer").getByText("base line 3").waitFor();
  await press("v");
  const second = page.locator(".secondPane");
  await second.getByText("base · line 3").waitFor();
  await second.locator(".source").first().hover();
  await press("Control+Shift+o");
  await rows.nth(1).waitFor();
  assert.deepEqual(await all(), ["NamedStore class", "named_gone function"]);
  await press("Escape");
  await press("Escape");
  await second.waitFor({ state: "detached" });
  await press("Alt+ArrowLeft");
  await code.locator(".source").first().waitFor();

  // Other boxes go on to this one, and none leaves the key to the browser.
  const left = () => page.evaluate(() => window.left);
  await page.evaluate(() => {
    window.left = 0;
    addEventListener("keydown", (e) => {
      if (e.ctrlKey && /^o$/i.test(e.key) && !e.defaultPrevented) window.left++;
    });
  });
  await press("Control+p");
  await page.getByRole("combobox", { name: "Find a file" }).waitFor();
  await press("Control+o");
  await field.fill("long enough");
  // The path is cut, and the name is not.
  const [name, place] = await rows
    .first()
    .evaluate((row) =>
      [...row.querySelectorAll(".cut")].map((el) => el.scrollWidth > el.clientWidth),
    );
  assert.deepEqual([name, place], [false, true]);
  await press("Escape");
  await press("?");
  await page.getByRole("combobox", { name: "Find a command" }).waitFor();
  await press("Control+Shift+o");
  await page.getByRole("combobox", { name: "Find a symbol in the file" }).waitFor();
  await press("Escape");
  await press("Control+,");
  await page.getByRole("dialog", { name: "Settings" }).waitFor();
  await press("Control+o");
  assert.equal(await field.count(), 0);
  await press("Escape");
  assert.equal(await left(), 0);

  // The file of the pane that the pointer is in.
  await press("v");
  await second.locator(".source").first().waitFor();

  // The jump is in the history.
  await press("Alt+ArrowLeft");
  await page.locator('.code[aria-label="named/words.txt"]').waitFor();
  await press("Control+Shift+o");
  await says("does not read the names in this kind of file");
  await press("Escape");
  await second.locator(".source").first().hover();
  await press("Control+Shift+o");
  await page.locator(".lookup .where").getByText("named/store.py").waitFor();
  await rows.filter({ hasText: "NamedStore.keep" }).click();
  await second.getByText("head · line 5").waitFor();
  assert.equal(await page.locator('.code[aria-label="named/words.txt"]').count(), 1);
  await press("Escape");
  agent("withdraw", { review_id: review.review_id });
  git("reset", "-q", "HEAD~1");
  rmSync(folder, { recursive: true });
}
