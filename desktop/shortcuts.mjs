import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { point } from "./navigation.mjs";

// Changes keys in the settings window and from the command line, and uses them in
// every part of the window. `other` is a browser tab, which follows along.
export async function shortcuts(page, other, repo, env, rvw, window) {
  mkdirSync(join(repo, "fruit"), { recursive: true });
  const run = (binary, args, input) =>
    execFileSync(binary, args, {
      cwd: repo,
      env: { ...env, RVW_SESSION: "shortcuts-test" },
      encoding: "utf8",
      input,
      timeout: 15000,
    });
  const git = (...args) =>
    run("git", ["-c", "user.name=Example", "-c", "user.email=example@example.invalid", ...args]);
  const code = (n) =>
    `function weigh(pear) {\n  return ${n} * pear;\n}\nweigh(1);\nweigh(2);\nweigh(3);\n${"// Pears\n".repeat(60)}`;
  writeFileSync(join(repo, "code.js"), code(1));
  writeFileSync(join(repo, "sales.py"), "total = sum([1, 2])\n");
  writeFileSync(join(repo, "fruit/pears.md"), "# Pears\n");
  git("init", "-q", "-b", "main");
  git("add", ".");
  git("commit", "-qm", "Pears");
  writeFileSync(join(repo, "code.js"), code(2));
  git("commit", "-qam", "Weigh");
  const paths = ["code.js", "sales.py", "fruit/pears.md"];
  const review = JSON.parse(
    run(
      rvw,
      ["submit", "--input", "-", "--json"],
      JSON.stringify({
        repo,
        head: "HEAD",
        base: "HEAD~1",
        mode: "non_blocking",
        items: paths.map((path) => ({ path })),
      }),
    ),
  );
  const config = (values) =>
    run(rvw, [
      "config",
      "set",
      "--changes",
      JSON.stringify(
        Object.entries(values).map(([id, value]) => ({ key: `shortcuts.${id}`, value })),
      ),
    ]);
  const read = (id) =>
    JSON.parse(run(rvw, ["config", "get", `shortcuts.${id}`, "--json"])).settings[0].value;
  // Both windows read what changed without a reload.
  const live = async (change) => {
    const reads = [page, other].map((at) =>
      at.waitForResponse(
        (r) =>
          r.url().endsWith("/owner/find_settings") &&
          r.request().postDataJSON().keys?.includes("shortcuts.close"),
      ),
    );
    await change();
    for (const reply of reads) await (await reply).finished();
    await page.evaluate(() => new Promise(requestAnimationFrame));
  };
  const press = (key) => page.keyboard.press(key);
  const button = (name, at = page) => at.getByRole("button", { name, exact: true });
  const dialog = (name) => page.getByRole("dialog", { name, exact: true });
  const gone = (what) => what.waitFor({ state: "hidden" });
  const current = (path, at = page) =>
    at.locator(`.item.current[data-item]`).filter({ hasText: path }).waitFor();
  const shown = (path) => page.locator(`.code[aria-label="${path}"] .source`).first().waitFor();
  const focused = (selector) =>
    page.waitForFunction((selector) => document.activeElement?.matches(selector), selector);
  for (const at of [page, other]) {
    // Without this the open window would take the browser tab's link.
    await at.goto(`${review.url}?browser`);
    await current("code.js", at);
  }
  await shown("code.js");
  await page.clearPageErrors();

  // Press the keys on a row.
  const settings = dialog("Settings");
  const row = (name) => settings.getByRole("group", { name, exact: true });
  const keys = (name) => row(name).locator(".shortcutKey > .btn");
  const showKeys = async () => {
    await page
      .locator("footer")
      .getByRole("button", { name: /Commands/ })
      .click();
    await button("Change shortcuts").click();
    await row("Next item").waitFor();
  };
  await showKeys();
  await row("Next item").locator(".about strong").click();
  await page.keyboard.down("Alt");
  assert.deepEqual(await keys("Next item").allTextContents(), ["Alt-…", "+"]);
  await live(() => press("n"));
  await page.keyboard.up("Alt");
  assert.deepEqual(await keys("Next item").allTextContents(), ["Alt-n", "+"]);
  assert.deepEqual(read("next_item"), ["Alt-n"]);
  // The other window shows the key, and only that key works.
  await other.locator("footer kbd").getByText("Alt-n", { exact: true }).waitFor();
  await other.getByText(/^Reader \d+ · Next item · Alt-n$/).waitFor();
  await other.keyboard.press("j");
  await other.keyboard.press("Alt+n");
  await current("sales.py", other);
  // Neither Escape nor Tab becomes a key by accident, and repeats do nothing.
  await keys("Next item").first().click();
  await press("Escape");
  await keys("Next item").first().click();
  await press("Tab");
  assert.deepEqual(await keys("Next item").allTextContents(), ["Alt-n", "+"]);
  await keys("Next item").first().focus();
  for (let i = 0; i < 3; i++) await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  assert.deepEqual(await keys("Next item").allTextContents(), ["Press the keys", "+"]);
  await press("Escape");
  // Escape can still be the key of a command that has it by default.
  for (const key of ["F9", "Escape"]) {
    await row("Focus code").locator(".about strong").click();
    await live(() => press(key));
    assert.deepEqual(read("focus_code"), [key]);
  }
  // A second key, which another command has. Both keep it until told otherwise.
  await button("Add a key for Next item").click();
  await live(() => press("x"));
  const clash = row("Next item").getByRole("alert");
  assert.match(await clash.textContent(), /^x is also Check off\./);
  await clash.getByRole("button", { name: "Keep both" }).click();
  await gone(clash);
  assert.deepEqual([read("next_item"), read("check_off")], [["Alt-n", "x"], ["x"]]);
  for (const [name, also] of [
    ["Next item", "Check off"],
    ["Check off", "Next item"],
  ])
    await row(name).getByText(`x is also ${also}.`).waitFor();
  // The same key again changes nothing, so there is nothing to settle.
  await button("Change x for Next item").click();
  await press("x");
  assert.equal(await clash.count(), 0);
  await live(() => button("Remove x from Next item").click());
  // Replacing a key offers the old one to the command that had the new one.
  await button("Change Alt-n for Next item").click();
  await live(() => press("x"));
  await live(() => clash.getByRole("button", { name: "Swap" }).click());
  assert.deepEqual([read("next_item"), read("check_off")], [["x"], ["Alt-n"]]);
  assert.equal(await clash.count(), 0);
  await button("Add a key for Next item").click();
  await live(() => press("Alt+n"));
  await live(() => clash.getByRole("button", { name: "Remove it there" }).click());
  assert.deepEqual([read("next_item"), read("check_off")], [["x", "Alt-n"], []]);
  // Escape closes and also clears the selection, in turn. The tree has its own arrows.
  for (const name of ["Clear selection", "Move up"]) {
    assert.doesNotMatch(await row(name).textContent(), /is also/);
  }
  await live(() => button("Reset Next item").click());
  assert.deepEqual(read("next_item"), ["j"]);
  // Type the keys. One that does not exist says so.
  await button("Change j for Next item").click();
  await button("Type it").click();
  const typed = row("Next item").getByLabel("Keys for Next item");
  await typed.fill("ctrl+foo");
  await typed.press("Enter");
  await row("Next item").getByText('"ctrl+foo" is not a key').waitFor();
  await button("Use current").click();
  await button("Change j for Next item").click();
  await button("Type it").click();
  await typed.fill("cmd+J ↓");
  await live(() => typed.press("Enter"));
  assert.deepEqual(read("next_item"), ["Ctrl-j", "ArrowDown"]);
  // Find a command by its name or its key.
  const search = page.getByLabel("Search settings");
  const found = settings.locator(".setting > legend");
  await keys("Next item").first().click();
  await search.click();
  await press("w");
  assert.deepEqual(await found.allTextContents(), ["Where used"]);
  await search.fill("ctrl+j");
  assert.deepEqual(await found.allTextContents(), ["Next item"]);
  await search.fill("");
  await live(() => button("Reset shortcuts").click());

  // Every part of the window that reads keys follows the table.
  await live(() =>
    config({
      add_item: ["Ctrl-w"],
      answer_1: ["b"],
      back: ["F7"],
      cancel_drag: ["F9"],
      check_off: ["Space"],
      choose_next: ["Ctrl-j"],
      choose_previous: ["Ctrl-k"],
      close: ["F4", "z"],
      commands: ["F1"],
      definition: ["Alt-g"],
      divider_right: ["d"],
      next_location: ["F6"],
      next_match: ["F3"],
      open: ["Ctrl-o"],
      peek: ["Alt-v"],
      pointed_down: ["n"],
      post: ["Ctrl-s"],
      previous_match: ["Shift-F3"],
      settings: ["F2"],
      tree_down: ["s"],
      tree_open: ["a"],
      zoom_in: ["F10"],
      zoom_reset: ["F11"],
    }),
  );
  await row("Next item").waitFor();
  assert.equal(await row("Add item").getByText("The browser keeps").count(), window ? 0 : 1);
  await row("Toggle changes only").getByText("z is also Close what is open.").waitFor();
  // Escape no longer closes anything, also when pressed again.
  await search.fill("w");
  await press("Escape");
  assert.equal(await search.inputValue(), "");
  await press("Escape");
  await press("Escape");
  assert.ok(await settings.isVisible());
  assert.match(await button("F4 z Close").textContent(), /F4/);
  await press("F4");
  await gone(settings);
  // Space presses a focused button, also when it is a shortcut.
  const palette = dialog("Commands and keys");
  await page
    .locator("footer")
    .getByRole("button", { name: /Commands/ })
    .focus();
  await press("Space");
  await palette.waitFor();
  await press("F4");
  await gone(palette);
  // Settings opens on its first group again.
  await press("F2");
  await settings.getByRole("group", { name: "Color scheme" }).waitFor();
  await page.locator(".settingsMain").click({ position: { x: 5, y: 5 } });
  await press("z");
  await gone(settings);
  await press("F1");
  await page.getByLabel("Find a command").fill("Find a file");
  await press("Control+o");
  const files = page.getByRole("textbox", { name: "Find a file" });
  await files.waitFor();
  await files.fill("e");
  const chosen = () => page.locator(".finder .chosen").getAttribute("aria-label");
  const before = await chosen();
  await press("Control+j");
  assert.notEqual(await chosen(), before);
  await press("Control+k");
  assert.equal(await chosen(), before);
  await files.fill("code");
  await press("Control+o");
  await gone(files);
  await focused(".code");
  // The search.
  await press("Control+f");
  const field = page.getByLabel("Search in the file", { exact: true });
  await field.fill("weigh");
  const count = (n) => page.locator(".findBar").getByText(`${n} / 4`).waitFor();
  await count(0);
  await press("F3");
  await count(1);
  await press("F3");
  await count(2);
  await press("Shift+F3");
  await count(1);
  await press("F4");
  await gone(field);
  // The names, their lists and the definition.
  await point(page, "weigh(2)", "weigh");
  await press("Alt+v");
  const peek = page.locator(".peek");
  await peek.waitFor();
  await press("F4");
  await gone(peek);
  await press("w");
  const list = page.locator(".locations");
  const place = (text) => list.locator(".locationCount").getByText(text, { exact: true }).waitFor();
  await place("3");
  await press("F6");
  await place("1 / 3");
  await list.locator(".results").hover();
  await press("n");
  await place("2 / 3");
  await press("F4");
  await gone(list);
  // The comment box and the feedback list, which has nothing to open yet.
  await press("t");
  await press("Control+o");
  await press("F4");
  await press("c");
  const draft = page.locator(".blurb textarea");
  await draft.fill("Weigh the pears");
  assert.match(await page.locator(".blurbActions").textContent(), /F4 Keep draft/);
  await press("Control+s");
  await gone(draft);
  await press("t");
  const feedback = page.locator(".feedbackMenu");
  assert.match(
    await feedback.locator("small").first().textContent(),
    /(Ctrl|⌘)-k (Ctrl|⌘)-j Choose/,
  );
  await feedback.getByRole("option").getByText("Weigh the pears").waitFor();
  await press("Control+o");
  await page.locator(".threadLog").getByText("Weigh the pears").waitFor();
  await press("F4");
  await gone(page.locator(".blurb"));
  // The file tree, the panel edge and the branch picker.
  await page.locator(".tree").focus();
  const at = page.locator(".tree .cursor");
  const file = await at.getAttribute("data-path");
  await press("s");
  assert.notEqual(await at.getAttribute("data-path"), file);
  const edge = page.locator(".divider.panelEdge");
  const width = () => edge.getAttribute("aria-valuenow");
  await edge.focus();
  const automatic = await width();
  await press("d");
  const wide = await width();
  assert.notEqual(wide, automatic);
  const box = await edge.boundingBox();
  const middle = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.move(...middle);
  await page.mouse.down();
  await page.mouse.move(middle[0] + 30, middle[1]);
  while ((await width()) === wide) await page.waitForTimeout(20);
  await press("Escape");
  assert.notEqual(await width(), wide);
  await press("F9");
  assert.equal(await width(), wide);
  await page.mouse.up();
  await edge.focus();
  await press("Shift+ArrowLeft");
  assert.notEqual(await width(), wide);
  await press("F1");
  await page.getByLabel("Find a command").fill("move divider left · ");
  await page.locator("dialog .option").first().click();
  await press("Shift+d");
  await page.getByLabel("Search branches, tags or commits").fill("main");
  await press("F4");
  await gone(page.locator(".picker"));
  // An answer, and the offline reference.
  await press("r");
  const answers = page.locator("dialog .option");
  assert.equal(await answers.first().locator("kbd").textContent(), "b");
  await press("b");
  assert.equal(await answers.first().getAttribute("aria-pressed"), "true");
  await press("F4");
  await page.goto(review.items[1].url);
  await shown("sales.py");
  await point(page, "total =", "sum");
  await press("Alt+g");
  const reference = page.locator("dialog.reference[open]");
  assert.match(await reference.locator(".refFoot").textContent(), /F4 or z or F7 to return/);
  await press("Escape");
  await press("Escape");
  await press("F7");
  await gone(reference);
  // The launcher.
  await press("Shift+l");
  const launcher = page.getByLabel("Search reviews and repositories");
  await launcher.fill("weigh");
  await press("F2");
  await settings.waitFor();
  await press("F4");
  await gone(settings);
  await press("F4");
  await gone(launcher);
  if (window) {
    const zoom = () => window.evaluate((w) => w.webContents.getZoomFactor());
    const start = await zoom();
    await press("F10");
    while ((await zoom()) <= start) await page.waitForTimeout(20);
    await press("F11");
    while ((await zoom()) !== 1) await page.waitForTimeout(20);
    await window.evaluate((w, start) => w.webContents.setZoomFactor(start), start);
  }

  // With no keys at all, a pointer still finds every command and puts the keys back.
  const ids = JSON.parse(run(rvw, ["config", "search", "shortcuts.", "--json"])).settings.map((s) =>
    s.key.slice(10),
  );
  await live(() => config(Object.fromEntries(ids.map((id) => [id, []]))));
  assert.equal(await page.locator("footer kbd").count(), 0);
  for (const key of ["j", "Shift+?", "Control+p", "Escape"]) await press(key);
  assert.equal(await page.locator("dialog").count(), 0);
  await current("sales.py");
  await page
    .locator("footer")
    .getByRole("button", { name: /Commands/ })
    .click();
  await page.getByLabel("Find a command").fill("previous item");
  await page.locator("dialog .option").first().click();
  await current("code.js");
  await showKeys();
  await live(() => button("Reset shortcuts").click());
  assert.deepEqual(read("next_item"), ["j"]);
  // No two default keys clash.
  assert.equal(await settings.getByText(/ is also /).count(), 0);
  await press("Escape");
  await gone(settings);
  await press("j");
  await current("sales.py");
  await press("Shift+?");
  await palette.waitFor();
  await press("Escape");
  // Only a browser tab points out the keys the browser takes, and it zooms by itself.
  const free = await other.evaluate(() =>
    document.body.dispatchEvent(
      new KeyboardEvent("keydown", { key: "=", ctrlKey: true, bubbles: true, cancelable: true }),
    ),
  );
  assert.ok(free);
  await live(() => config({ add_item: ["Ctrl-w"] }));
  await other.keyboard.press("Control+,");
  await other.getByLabel("Search settings").fill("add item");
  await other.getByText(/The browser keeps (Ctrl|⌘)-w for itself\./).waitFor();
  await live(() => config({ add_item: [] }));
  await other.keyboard.press("Escape");
  assert.deepEqual(await page.pageErrors(), []);
  run(rvw, ["withdraw", "--input", "-"], JSON.stringify({ review_id: review.review_id }));
}
