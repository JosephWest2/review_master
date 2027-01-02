import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { isDeepStrictEqual } from "node:util";
import { closeSecond, point } from "./navigation.mjs";
import { liveBody, news } from "./responses.mjs";

const table = Object.values(
  JSON.parse(readFileSync(new URL("../client/src/shortcuts.json", import.meta.url), "utf8")),
).flatMap((rows) => Object.entries(rows));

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
    `function weigh(pear) {\n  return ${n} * pear;\n}\nweigh(1);\nweigh(2);\nweigh(3);\n${n > 1 ? "" : "// Plums\n"}${"// Pears\n".repeat(60)}`;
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
        title: "Weigh twice",
        mode: "non_blocking",
        items: paths.map((path, i) => ({
          path,
          // Its command is only there with a note.
          note: path.endsWith(".md") ? "Count again." : undefined,
          lines: i
            ? undefined
            : [
                [1, 2],
                [4, 6],
              ],
        })),
      }),
    ),
  );
  const change = (changes) => run(rvw, ["config", "set", "--changes", JSON.stringify(changes)]);
  const config = (values) =>
    change(Object.entries(values).map(([id, value]) => ({ key: `shortcuts.${id}`, value })));
  const modified = () =>
    JSON.parse(run(rvw, ["config", "list", "--modified", "--json"])).settings.map((s) => [
      s.key,
      s.value,
    ]);
  const untouched = modified();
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
  // A change from outside, once the settings window shows it. That is the answer
  // to the newest read of the list. An older one can still be on its way.
  const elsewhere = async (values) => {
    const lists = (r) => r.url().endsWith("/owner/find_settings") && r.postData() === "{}";
    let newest;
    const note = (r) => {
      if (lists(r)) newest = r;
    };
    page.on("request", note);
    const shown = page.waitForResponse(async (r) => {
      if (!lists(r.request())) return false;
      const rows = (await liveBody(r))?.settings ?? [];
      return (
        r.request() === newest &&
        Object.entries(values).every(([id, value]) =>
          isDeepStrictEqual(rows.find((s) => s.key === `shortcuts.${id}`)?.value, value),
        )
      );
    });
    await live(() => config(values));
    await shown;
    page.off("request", note);
    await page.evaluate(() => new Promise(requestAnimationFrame));
  };
  // Whether the page left a key to the browser. `init` can say it is part of a composition.
  const left = (init) =>
    page.evaluate(
      (init) =>
        document.activeElement.dispatchEvent(
          new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }),
        ),
      init,
    );
  const hold = async (key, times = 3) => {
    for (let i = 0; i < times; i++) await page.keyboard.down(key);
    await page.keyboard.up(key);
  };
  const press = (key) => page.keyboard.press(key);
  const button = (name, at = page) => at.getByRole("button", { name, exact: true });
  const dialog = (name) => page.getByRole("dialog", { name, exact: true });
  // The keys on the button that closes a window, and where they stand.
  const closingKeys = (at) =>
    button("Close", at)
      .locator("kbd")
      .evaluateAll((all) =>
        all.map((el) => {
          const { x, y, width } = el.getBoundingClientRect();
          return [el.textContent, x, y, width].join(" ");
        }),
      );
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
  const openPalette = () =>
    page
      .locator("footer")
      .getByRole("button", { name: /Commands/ })
      .click();
  const showKeys = async () => {
    await openPalette();
    await button("Change shortcuts").click();
    await row("Next item").waitFor();
  };
  await showKeys();
  // No key names an empty text as its description.
  const empty = await settings.locator("[aria-describedby]").evaluateAll(
    (all) =>
      all.filter((el) =>
        el
          .getAttribute("aria-describedby")
          .split(" ")
          .every((id) => !document.getElementById(id)?.textContent.trim()),
      ).length,
  );
  assert.equal(empty, 0);
  await row("Next item").locator(".about strong").click();
  await page.keyboard.down("Alt");
  assert.deepEqual(await keys("Next item").allTextContents(), ["Alt-…", "+"]);
  await live(() => press("n"));
  await page.keyboard.up("Alt");
  assert.deepEqual(await keys("Next item").allTextContents(), ["Alt-n", "+"]);
  assert.deepEqual(read("next_item"), ["Alt-n"]);
  // The other window shows the key, and only that key works.
  await other.locator("footer kbd").getByText("Alt-n", { exact: true }).waitFor();
  await other.locator('footer [aria-keyshortcuts="Alt+n"]').waitFor();
  await other
    .getByRole("button", { name: "Search all files" })
    .getByText(/Shift-f/)
    .waitFor();
  await other.getByText(/^Another window changed Next item → Alt-n$/).waitFor();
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
  await hold("Enter", 2);
  await left({ key: "a", isComposing: true });
  assert.deepEqual(await keys("Next item").allTextContents(), ["Press the keys", "+"]);
  // Holding a key ends the recording once, and closes nothing after that.
  await hold("Escape");
  await keys("Next item").first().click();
  await live(() => page.keyboard.down("q"));
  await press("Shift");
  await hold("q");
  assert.ok(await settings.isVisible());
  assert.deepEqual(read("next_item"), ["q"]);
  await live(() => config({ next_item: ["Alt-n"] }));
  await keys("Next item").first().getByText("Alt-n", { exact: true }).waitFor();
  // Keys as the keyboard sends them. The window sees those before the page does.
  const strike = (keyCode, types = ["keyDown", "keyUp"], modifiers = []) =>
    window.evaluate(
      (w, events) => {
        for (const event of events) w.webContents.sendInputEvent(event);
      },
      types.map((type) => ({ type, keyCode, modifiers })),
    );
  const scale = () => window.evaluate((w) => w.webContents.getZoomFactor());
  const start = window && (await scale());
  if (window) {
    // A key that zooms can be recorded, and holding it does not zoom.
    await row("Focus code").locator(".about strong").click();
    await live(() => strike("=", ["keyDown"], ["control"]));
    assert.deepEqual(read("focus_code"), ["Ctrl-="]);
    await strike("=", ["keyDown", "keyUp"], ["control", "isAutoRepeat"]);
    await page.evaluate(() => new Promise(requestAnimationFrame));
    assert.equal(await scale(), start);
  }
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
  // Also when the list has the new key before the save has answered.
  const write = "**/owner/change_settings";
  await page.route(
    write,
    async (route) => {
      const list = page.waitForResponse(
        (r) =>
          r.url().endsWith("/owner/find_settings") &&
          !Object.keys(r.request().postDataJSON()).length,
      );
      const response = await route.fetch();
      await (await list).finished();
      await route.fulfill({ response });
    },
    { times: 1 },
  );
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
  for (const name of ["Next item", "Check off"]) await live(() => button(`Reset ${name}`).click());
  assert.deepEqual(read("next_item"), ["j"]);
  // A key given away and then taken back by a reset is a clash to settle again.
  await button("Change j for Next item").click();
  await live(() => press("x"));
  await live(() => clash.getByRole("button", { name: "Swap" }).click());
  await live(() => button("Reset Next item").click());
  await clash.filter({ hasText: "j is also Check off. Swapping gives it x" }).waitFor();
  await live(() => clash.getByRole("button", { name: "Swap" }).click());
  assert.deepEqual([read("next_item"), read("check_off")], [["j"], ["x"]]);
  // Type the keys. One that does not exist says so.
  await button("Change j for Next item").click();
  await button("Type it").click();
  const typed = row("Next item").getByLabel("Keys for Next item");
  await typed.fill("x ctrl+foo");
  await typed.press("Enter");
  await row("Next item").getByText('"ctrl+foo" is not a key').waitFor();
  // What was not saved has no clash to settle.
  assert.equal(await button("Keep both").count(), 0);
  await button("Use current").click();
  // A swap waits while the other command has a change that is being saved. When
  // that is refused, its new key stays there to try again, and is not swapped away.
  const previous = row("Previous item");
  const swap = clash.getByRole("button", { name: "Swap" });
  const refused = { status: 500, json: { error: { message: "Refused" } } };
  await button("Change j for Next item").click();
  await live(() => press("k"));
  const answer = Promise.withResolvers();
  await page.route(
    write,
    async (route) => {
      await answer.promise;
      await route.fulfill(refused);
    },
    { times: 1 },
  );
  await button("Add a key for Previous item").click();
  await press("F9");
  assert.ok(await swap.isDisabled());
  answer.resolve();
  await clash.getByText("It has a change that was not saved.").waitFor();
  assert.equal(await clash.getByRole("button", { name: /Swap|Remove/ }).count(), 0);
  assert.deepEqual(await keys("Previous item").allTextContents(), ["k", "F9", "+"]);
  await live(() => previous.getByRole("button", { name: "Retry" }).click());
  await live(() => swap.click());
  await gone(clash);
  assert.deepEqual([read("next_item"), read("previous_item")], [["k"], ["j", "F9"]]);
  for (const name of ["Next item", "Previous item"])
    await live(() => button(`Reset ${name}`).click());
  await elsewhere({ previous_item: ["k", "F7"] });
  await button("Change j for Next item").click();
  await button("Type it").click();
  await typed.fill("k F7 x");
  await live(() => typed.press("Enter"));
  assert.match(await clash.first().textContent(), /^k is also Previous item\. Swapping gives it j/);
  assert.match(await clash.last().textContent(), /^x is also Check off\. Swapping gives it j/);
  // After a refused swap the old key is still there to give, from here alone.
  const settle = (key, name) => clash.filter({ hasText: `${key} is also` }).getByText(name);
  await page.route(write, (route) => route.fulfill(refused), { times: 1 });
  await settle("k", "Swap").click();
  await previous.getByText("k is still shared with Next item. Refused").waitFor();
  assert.equal(await previous.getByRole("button", { name: "Retry" }).count(), 0);
  assert.match(await clash.first().textContent(), /^k is also Previous item\. Swapping gives it j/);
  // It is given away once.
  await live(() => settle("F7", "Swap").click());
  for (const key of ["k", "x"]) await live(() => settle(key, "Remove it there").click());
  await gone(clash);
  assert.deepEqual([read("previous_item"), read("check_off")], [["j"], []]);
  for (const name of ["Previous item", "Check off", "Next item"])
    await live(() => button(`Reset ${name}`).click());
  // A change from elsewhere while a key is recorded or typed is not lost.
  for (const typing of [false, true]) {
    await elsewhere({ next_item: ["j", "F4"] });
    await button("Change j for Next item").click();
    await elsewhere({ next_item: ["F4"] });
    if (typing) {
      await button("Type it").click();
      await typed.fill("F6");
      await press("Enter");
    } else await press("F6");
    await live(() => button("Use mine").click());
    assert.deepEqual(read("next_item"), ["F6", "F4"]);
  }
  await button("Change F6 for Next item").click();
  await button("Type it").click();
  await typed.fill("F5");
  await elsewhere({ next_item: ["F12"] });
  assert.equal(await typed.inputValue(), "F5");
  await typed.press("Enter");
  await button("Use current").click();
  assert.deepEqual(await keys("Next item").allTextContents(), ["F12", "+"]);
  await button("Change F12 for Next item").click();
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
  // A row stays when its key changes, with the clash to settle.
  for (const [text, old, key, other] of [
    ["ctrl+j", /-j for/, "x", "Check off"],
    ["x", "Change x for Next item", "k", "Previous item"],
  ]) {
    await search.fill(text);
    const rows = await found.allTextContents();
    assert.ok(rows.includes("Next item") && rows.length < 3, rows.join());
    await row("Next item").getByRole("button", { name: old }).first().click();
    await live(() => press(key));
    assert.match(await clash.textContent(), new RegExp(`^${key} is also ${other}`));
    assert.deepEqual(await found.allTextContents(), rows);
  }
  // The same key again changes nothing.
  await search.fill("");
  await button("Change e for Reveal file").click();
  await press("e");
  await live(() => config({ add_item: ["F8"] }));
  assert.equal(await button("Reset Reveal file").count(), 0);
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
      second_pane: ["Alt-v"],
      close_second_pane: ["F4"],
      pointed_down: ["n"],
      post: ["Ctrl-s", "Ctrl-p"],
      previous_match: ["Shift-F3", "k"],
      settings: ["F2", "o"],
      tree_down: ["s"],
      tree_open: ["a"],
      zoom_in: ["F10", "Ctrl-+", "F12", "Ctrl-ArrowUp"],
      zoom_out: ["y", "F12"],
      zoom_reset: ["F11", "Enter", "ArrowUp"],
    }),
  );
  await row("Next item").waitFor();
  assert.equal(await row("Add item").getByText("The browser keeps").count(), window ? 0 : 1);
  await row("Toggle changes only").getByText("z is also Close what is open.").waitFor();
  // The search bar and a comment box can be open while the code has the focus.
  for (const [name, clash] of [
    ["Previous match", "k is also Previous item."],
    ["Previous item", "k is also Previous match."],
    ["Post comment, push, reply or answer", /p is also Find a file\./],
    ["Find a file", /p is also Post comment, push, reply or answer\./],
  ])
    await row(name).getByText(clash).waitFor();
  // A letter works beside a field and is typed in it.
  await row("Settings").getByText("In a text field, o goes to the text.").waitFor();
  assert.equal(await row("Settings").getByText("F2 goes to the text").count(), 0);
  await row("Zoom out").getByText("In a text field, y goes to the text.").waitFor();
  await row("Actual size").getByText("In a text field, Enter goes to the text.").waitFor();
  // A closing letter is typed in a field. Escape no longer closes anything,
  // also when pressed again.
  await search.fill("w");
  await press("z");
  assert.equal(await search.inputValue(), "wz");
  if (window) {
    await strike("y", ["keyDown", "char", "keyUp"]);
    await page.waitForFunction((el) => el.value === "wzy", await search.elementHandle());
  }
  await press("Escape");
  assert.equal(await search.inputValue(), "");
  await press("Escape");
  await press("Escape");
  assert.ok(await settings.isVisible());
  const closing = button("Close", settings);
  assert.match(await closing.textContent(), /F4/);
  assert.equal(await closing.getAttribute("aria-keyshortcuts"), "F4 z");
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
  const hint = await closingKeys(palette);
  assert.deepEqual(
    hint.map((key) => key.split(" ")[0]),
    ["F4", "z"],
  );
  await palette.getByRole("button", { name: "Change shortcuts" }).focus();
  assert.deepEqual(await closingKeys(palette), hint);
  await press("F4");
  await gone(palette);
  // Settings opens on its first group again.
  await press("F2");
  await settings.getByRole("group", { name: "Color scheme", exact: true }).waitFor();
  await search.focus();
  const inField = await closingKeys(settings);
  await page.locator(".settingsMain").click({ position: { x: 5, y: 5 } });
  assert.equal(await search.evaluate((el) => el === document.activeElement), false);
  assert.deepEqual(await closingKeys(settings), inField);
  await press("z");
  await gone(settings);
  await press("F1");
  await page.getByLabel("Find a command").fill("Find a file");
  await press("Control+o");
  const files = page.getByRole("combobox", { name: "Find a file" });
  await files.waitFor();
  await files.fill("e");
  const chosen = () => page.locator(".finder .chosen").getAttribute("aria-label");
  const before = await chosen();
  await press("Control+j");
  assert.notEqual(await chosen(), before);
  await press("Control+k");
  assert.equal(await chosen(), before);
  await files.fill("code");
  // An input method uses these keys itself.
  for (const key of ["F4", "Escape"]) assert.ok(await left({ key, isComposing: true }));
  assert.ok(await files.isVisible());
  assert.ok(!(await left({ key: "o", ctrlKey: true })));
  await gone(files);
  await focused(".code");
  // The notices of all those changes would cover the code.
  const fresh = async () => {
    await page.reload();
    await shown("code.js");
    await page.locator(".code").focus();
  };
  await fresh();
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
  const second = page.locator(".secondPane");
  await second.waitFor();
  await press("F4");
  await gone(second);
  await press("w");
  const list = page.locator(".locations");
  const place = (text) => list.locator(".locationCount").getByText(text, { exact: true }).waitFor();
  await place("3");
  await press("F6");
  await place("1 / 3");
  await press("Control+Shift+F6");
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
  // A field under a window takes text again when the window closes.
  await draft.fill("Weigh the ");
  await press("F1");
  await palette.waitFor();
  await press("F4");
  await gone(palette);
  await page.keyboard.type("pears");
  assert.equal(await draft.inputValue(), "Weigh the pears");
  assert.match(await page.locator(".blurbActions").textContent(), /F4 Keep draft/);
  if (window) {
    // A comment keeps the keys that write and move in it.
    await draft.fill("Weigh");
    await strike("Enter", ["keyDown", "char", "keyUp"]);
    await strike("Up");
    await page.waitForFunction(
      (el) => el.value === "Weigh\n" && el.selectionStart < 6,
      await draft.elementHandle(),
    );
    await strike("Up", ["keyDown", "keyUp"], ["control"]);
    assert.ok(await left({ key: "ArrowUp", ctrlKey: true }));
    assert.equal(await scale(), start);
    await draft.fill("Weigh the pears");
  }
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
  await press("ArrowLeft");
  assert.notEqual(await width(), wide);
  await press("Shift+d");
  await page.getByLabel("Search branches, tags or commits").fill("main");
  await press("F4");
  await gone(page.locator(".picker"));
  // An answer, and the offline reference.
  await press("r");
  const answers = page.locator("dialog .option");
  assert.equal(await answers.first().locator("kbd").textContent(), "b");
  // A letter is always text for the comment here, so none is shown as closing.
  const respond = page.locator("dialog[open]");
  assert.match((await closingKeys(respond)).join(), /^F4 [^,]+$/);
  assert.equal(await button("Close", respond).getAttribute("aria-keyshortcuts"), "F4");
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
  await launcher.fill("wei");
  await press("F2");
  await settings.waitFor();
  await press("F4");
  await gone(settings);
  await page.keyboard.type("gh");
  assert.equal(await launcher.inputValue(), "weigh");
  assert.ok(!(await left({ key: "o", ctrlKey: true })));
  await gone(launcher);
  await shown("code.js");
  if (window) {
    const zoom = async (key, done, ...how) => {
      await strike(key, ...how);
      for (let i = 0; i < 100 && !done(await scale()); i++) await page.waitForTimeout(20);
      assert.ok(done(await scale()), `${key} zooms, now ${await scale()} from ${start}`);
    };
    await zoom("F10", (now) => now > start);
    await zoom("y", (now) => now === start);
    // A key of two zoom commands does the first, as a letter does.
    await zoom("F12", (now) => now > start);
    await zoom("y", (now) => now === start);
    // Any of them ends a middle-click scroll.
    const box = await page.locator(".code").boundingBox();
    const centre = [box.x + box.width / 2, box.y + box.height / 2];
    await page.mouse.click(...centre, { button: "middle" });
    await page.locator(".autoscroll").waitFor();
    await zoom("F10", (now) => now > start);
    await gone(page.locator(".autoscroll"));
    await zoom("y", (now) => now === start);
    // An input method keeps its keys, and letting go of one does nothing. A message
    // that is not a list changes none.
    await window.evaluate((w) => {
      for (const how of [{ type: "keyDown", isComposing: true }, { type: "keyUp" }])
        w.webContents.emit("before-input-event", { preventDefault() {} }, { key: "F10", ...how });
    });
    assert.equal(await scale(), start);
    await page.evaluate(() =>
      document.dispatchEvent(new CustomEvent("rvw-zoom_keys", { detail: "F10" })),
    );
    // The keys also work on a page that does not run the client.
    await page.goto(new URL("/health", review.url).href);
    await zoom("+", (now) => now > start, ["keyDown", "keyUp"], ["control", "shift"]);
    await zoom("F11", (now) => now === 1);
    // They stay in use while a page waits for its settings.
    const settled = Promise.withResolvers();
    const find = "**/owner/find_settings";
    await page.route(find, async (route) => {
      await settled.promise;
      await route.continue();
    });
    await page.goBack();
    await page.locator("#root > *").first().waitFor();
    await zoom("F10", (now) => now > 1);
    settled.resolve();
    await shown("code.js");
    await page.unroute(find);
    await window.evaluate((w, start) => w.webContents.setZoomFactor(start), start);
  }

  // With no keys at all, a pointer still finds every command and puts the keys back.
  await live(() => config(Object.fromEntries(table.map(([id]) => [id, []]))));
  assert.equal(await page.locator("footer kbd").count(), 0);
  for (const key of ["j", "Shift+?", "Control+p", "Escape"]) await press(key);
  assert.equal(await page.locator("dialog").count(), 0);
  await current("code.js");
  const pick = async (name) => {
    await openPalette();
    await page.getByLabel("Find a command").fill(name);
    await page.locator("dialog .option").first().click();
  };
  await pick("next item");
  await current("sales.py");
  // A draft and a discussion stay open for the commands that act on them.
  await shown("sales.py");
  await pick("comment on target");
  await draft.fill("Too few pears");
  await pick("post comment");
  await gone(draft);
  await pick("open thread");
  await page.locator(".threadLog").getByText("Too few pears").waitFor();
  await pick("resolve thread");
  await button("Reopen").waitFor();
  await showKeys();
  await live(() => button("Reset shortcuts").click());
  assert.deepEqual(read("next_item"), ["j"]);
  // The default keys have nothing to point out.
  assert.equal(await settings.getByText(/ is also | goes to the text/).count(), 0);
  await press("Escape");
  await gone(settings);
  await press("k");
  await current("code.js");
  await shown("code.js");

  // The command list has every command, except those that only act inside
  // something open or in progress. Some need the right moment.
  await fresh();
  const listed = new Set();
  const offers = async () => {
    await openPalette();
    await palette.waitFor();
    for (const name of await palette
      .locator(".option")
      .evaluateAll((all) => all.map((el) => el.firstChild.textContent)))
      listed.add(name);
    await press("Escape");
    await gone(palette);
  };
  await press("s");
  await page.locator(".code.split").waitFor();
  await press("Control+a");
  await offers();
  assert.ok(!listed.has("Next match"));
  await press("Escape");
  await press("s");
  await point(page, "weigh(2)", "weigh");
  await press("v");
  await page.locator(".secondPane .row").first().waitFor();
  await offers();
  await closeSecond(page);
  // Hints in the code follow the table too.
  await press("u");
  const removed = page.locator(".code:not(.split) .row", { has: page.locator(".removed") });
  await removed.waitFor();
  assert.match(await removed.getAttribute("aria-label"), /Shift-u to show/);
  await live(() => config({ removed_lines: ["Alt-u"] }));
  assert.match(await removed.getAttribute("aria-label"), /Alt-u to show/);
  await removed.locator(".removed").hover();
  await page.getByText("Click or Alt-u to show in place").waitFor();
  await offers();
  await press("Alt+u");
  await page.getByTitle("Click to fold the removed lines (Alt-u)").waitFor();
  await press("Alt+u");
  await live(() => change([{ key: "shortcuts.removed_lines" }]));
  await press("u");
  await point(page, "weigh(2)", "weigh");
  await press("w");
  await place("3");
  await offers();
  // A closing letter works from a checkbox too, and only Escape leaves it.
  const tick = page.locator('.item input[type="checkbox"]').first();
  await tick.focus();
  await press("q");
  await gone(list);
  await tick.focus();
  await press("q");
  assert.ok(await tick.evaluate((el) => el === document.activeElement));
  await press("Escape");
  await focused(".code");
  await press("Control+f");
  await field.fill("weigh");
  await count(0);
  await press("Control+Shift+Enter");
  await count(4);
  await page.locator(".code").focus();
  await offers();
  // Escape may repeat.
  await press("Control+Shift+p");
  await palette.waitFor();
  await hold("Escape");
  await gone(field);
  // A key that posts does so only in the box, not from the code or the search beside it.
  const choose = async (name) => {
    await press("Control+Shift+p");
    await page.getByLabel("Find a command").fill(name);
    // Some commands are there only once the page has the answer to the last one.
    await palette.locator(".option").filter({ hasText: name }).first().waitFor();
    await press("Enter");
  };
  await press("Control+f");
  await field.fill("weigh");
  await count(0);
  await page.locator(".code").focus();
  await press("c");
  await draft.fill("Which pears?");
  await choose("Focus code");
  await focused(".code");
  for (const shiftKey of [true, false])
    assert.ok(await left({ key: "Enter", ctrlKey: true, shiftKey }));
  await offers();
  await draft.focus();
  await press("Control+Shift+Enter");
  await gone(draft);
  await press("t");
  await feedback.getByRole("option").getByText("Which pears?").click();
  await page.locator(".threadLog").getByText("Which pears?").waitFor();
  await offers();
  await choose("Resolve thread");
  await button("Reopen").waitFor();
  await offers();
  await press("Escape");
  await choose("Hold until I publish");
  await press("c");
  await draft.fill("Any more?");
  await press("Control+Enter");
  await gone(draft);
  await offers();
  await choose("Send future comments immediately");
  // With a second revision.
  run(
    rvw,
    ["revise", "--input", "-"],
    JSON.stringify({ review_id: review.review_id, head: "HEAD", base: "HEAD~1" }),
  );
  await news(page).click();
  await gone(news(page));
  await offers();
  // From the repository to the review and a document.
  await press("Shift+l");
  await button("Explore pears").click();
  await gone(launcher);
  await offers();
  await press("Shift+l");
  await launcher.fill("weigh");
  await press("Enter");
  await gone(launcher);
  await current("code.js");
  await press("j");
  await current("sales.py");
  await press("j");
  await current("pears.md");
  await page.locator(".document").waitFor();
  await press("m");
  await shown("fruit/pears.md");
  await offers();
  // One says which revision it means.
  if (listed.has("What changed since revision 1"))
    listed.add("What changed since an earlier revision");
  const has = (text) => [...listed].some((name) => name.startsWith(text));
  const act = (place) =>
    ["code", "find", "comment", ...(window ? ["desktop"] : [])].includes(place);
  const expected = table.filter(([id]) => id !== "close" && (window || !id.startsWith("zoom")));
  assert.deepEqual(
    expected.filter(([, [name]]) => has(name)).map(([id]) => id),
    expected.filter(([, [, places]]) => places.split(" ").some(act)).map(([id]) => id),
  );
  // Only a browser tab points out the keys the browser takes, and it zooms by itself.
  const free = await other.evaluate(() =>
    document.body.dispatchEvent(
      new KeyboardEvent("keydown", { key: "=", ctrlKey: true, bubbles: true, cancelable: true }),
    ),
  );
  assert.ok(free);
  const taken =
    "Ctrl-w Ctrl-t Ctrl-n Ctrl-F4 Ctrl-PageUp Ctrl-PageDown Ctrl-Shift-w Ctrl-Shift-n Ctrl-Shift-t Alt-F4".split(
      " ",
    );
  await live(() => config({ add_item: [...taken, "Ctrl-1", "Ctrl-Shift-PageUp"] }));
  await other.keyboard.press("Control+,");
  await other.getByLabel("Search settings").fill("add item");
  const kept = other.getByText(/^The browser keeps/);
  await kept.first().waitFor();
  assert.deepEqual(
    (await kept.allTextContents()).map((text) => /keeps (\S+)/.exec(text)[1].replace("⌘", "Ctrl")),
    taken,
  );
  await live(() => change([{ key: "shortcuts.add_item" }]));
  // A newer daemon has a command that this page does not know.
  await other.route("**/owner/find_settings", async (route) => {
    const response = await route.fetch();
    const data = await response.json();
    const known = data.settings.find((s) => s.key === "shortcuts.answer_9");
    if (known?.label)
      data.settings.push({
        ...known,
        key: "shortcuts.answer_10",
        label: "Answer 10",
        value: ["x"],
      });
    await route.fulfill({ response, json: data });
  });
  await live(() => config({ add_item: ["F8"] }));
  await other.getByLabel("Search settings").fill("answer 10");
  await button("Change x for Answer 10", other).waitFor();
  await other.unroute("**/owner/find_settings");
  await live(() => change([{ key: "shortcuts.add_item" }]));
  await other.keyboard.press("Escape");
  // Long shortcuts in large text do not fit in one row at the bottom.
  const size = other.viewportSize();
  const footer = other.locator("footer");
  // The status does not take a row for itself where the hints fit.
  await other.setViewportSize({ width: 600, height: 900 });
  const { height } = await footer.boundingBox();
  const hints = await footer
    .locator("button")
    .evaluateAll((all) => all.reduce((sum, el) => sum + el.getBoundingClientRect().width, 0));
  await other.setViewportSize({ width: Math.ceil(hints) + 40, height: 900 });
  assert.equal((await footer.boundingBox()).height, height);
  await other.setViewportSize({ width: 1400, height: 900 });
  const long = ["commands", "comment", "next_item", "check_off", "reveal_file"];
  await live(() =>
    change([
      { key: "viewer.interface_scale", value: 150 },
      ...long.map((id, i) => ({ key: `shortcuts.${id}`, value: [`Alt-Ctrl-Shift-F${i + 1}`] })),
    ]),
  );
  await other.locator(".messages > div").first().waitFor();
  // Any notices above it leave both rows in view, also in a narrow window and under
  // the desktop title bar.
  const bounds = window && (await window.evaluate((w) => w.getBounds()));
  const resize = (width) => other.setViewportSize({ width, height: 900 });
  for (const [at, narrow] of [
    [other],
    [other, () => resize(700)],
    ...(window ? [[page, () => window.evaluate((w) => w.setSize(700, 900))]] : []),
  ]) {
    await narrow?.();
    if (narrow) await at.waitForFunction(() => innerWidth === 700);
    await at.locator("footer kbd").getByText("F1").waitFor();
    assert.deepEqual(
      await at.locator("footer button").evaluateAll((all) => {
        const notices = document.querySelector(".messages")?.getBoundingClientRect().bottom ?? 0;
        return all
          .filter((el) => {
            const box = el.getBoundingClientRect();
            // A narrow window leaves some hints out.
            if (!box.width) return false;
            return box.right > innerWidth || box.bottom > innerHeight || box.top < notices - 1;
          })
          .map((el) => el.textContent);
      }),
      [],
    );
  }
  await live(() =>
    change([{ key: "viewer.interface_scale" }, ...long.map((id) => ({ key: `shortcuts.${id}` }))]),
  );
  await other.setViewportSize(size);
  await window?.evaluate((w, bounds) => w.setBounds(bounds), bounds);
  // Later phases start from the settings that this one found.
  change([{ key: "viewer.panel_width" }]);
  assert.deepEqual(modified(), untouched);
  assert.deepEqual(await page.pageErrors(), []);
  run(rvw, ["withdraw", "--input", "-"], JSON.stringify({ review_id: review.review_id }));
}
