import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { listsAndFind } from "./find.mjs";
import { change, motion, saved } from "./installation.mjs";
import { frames, point } from "./navigation.mjs";
import { removedLines } from "./removed.mjs";
import { editorReady, layout, news, routesApply, setLayout, showing, since } from "./responses.mjs";
import { repositoryIndexes } from "./scip.mjs";
import { latePage, stableWrap } from "./scroll.mjs";
import { findsSymbols } from "./symbols.mjs";
import { textAndParts } from "./text.mjs";

// One button for how the code is shown. Its menu lies over the code, which stays as it
// is, and stays open for a second choice.
async function viewMenu(page) {
  const button = page.locator(".viewButton");
  const menu = page.getByRole("menu");
  const choice = (name) => menu.getByRole("menuitemradio", { name, exact: true });
  const wrap = menu.getByRole("menuitemcheckbox", { name: "Wrap lines", exact: true });
  const place = () =>
    page.evaluate(() =>
      [".code", ".code .row", ".code .source"].map((part) => {
        const { x, y, width, height } = document.querySelector(part).getBoundingClientRect();
        return [x, y, width, height];
      }),
    );
  const focused = (at) => at.evaluate((el) => el === document.activeElement);
  const before = await place();
  await button.click();
  assert.deepEqual(await place(), before, "the menu moves the code");
  assert.ok(await focused(choice("Split")), "the menu opens at what is chosen");
  const words = () => button.locator(".partial:visible").allTextContents();
  assert.deepEqual(await words(), []);
  await choice("Changes only").click();
  await choice("New only").click();
  await layout(page, "New only, Changes only").waitFor();
  assert.deepEqual(await words(), ["New only", "Changes only"]);
  // The keys beside the choices work here too, and the arrows go round.
  for (const key of ["z", "s"]) await page.keyboard.press(key);
  await layout(page, "Split, Whole file").waitFor();
  await page.keyboard.press("End");
  assert.ok(await focused(wrap));
  const wrapped = await wrap.getAttribute("aria-checked");
  const code = (on) => page.locator(on === "true" ? ".code.wrap" : ".code:not(.wrap)").waitFor();
  await code(wrapped);
  for (const on of [String(wrapped !== "true"), wrapped]) {
    await page.keyboard.press("Space");
    await code(on);
    assert.equal(await wrap.getAttribute("aria-checked"), on);
  }
  await page.keyboard.press("ArrowDown");
  assert.ok(await focused(choice("Unified")));
  // A click on a line between the groups leaves the keys to the menu.
  await menu
    .locator("> div")
    .nth(1)
    .click({ position: { x: 60, y: 0 } });
  await page.keyboard.press("Escape");
  await menu.waitFor({ state: "hidden" });
  assert.ok(await focused(button), "the focus is lost with the menu");
  // It does not stay open without the focus.
  for (const leaves of ["Shift+Tab", "Control+f"]) {
    await button.click();
    await page.keyboard.press(leaves);
    await menu.waitFor({ state: "hidden" });
    assert.equal(await focused(button), false, leaves);
  }
  await page.keyboard.press("Escape");
  await page.locator(".findBar").waitFor({ state: "detached" });
  // It stays under the button in a window that changes its size.
  const size = page.viewportSize();
  const under = () =>
    page.waitForFunction(() => {
      const [at, menu] = [".viewButton", ".menu"].map((part) =>
        document.querySelector(part).getBoundingClientRect(),
      );
      return Math.abs(menu.right - at.right) < 1 && Math.abs(menu.top - at.bottom - 4) < 1;
    });
  await button.click();
  await under();
  const { x } = await button.boundingBox();
  await page.setViewportSize({ width: size.width - 300, height: size.height });
  await under();
  assert.notEqual((await button.boundingBox()).x, x);
  await page.keyboard.press("Escape");
  await page.setViewportSize(size);
  for (const closes of [button, page.locator("h1").first()]) {
    await button.click();
    await menu.waitFor();
    await closes.click();
    await menu.waitFor({ state: "hidden" });
  }
}

async function diffViews(page) {
  const code = page.locator(".code");
  const pressed = (name) => showing(page, name).waitFor();
  const file = async (path) => {
    await page.locator(`.file[data-path="${path}"]`).click();
    await page.locator(`.code[aria-label="${path}"] .source`).first().waitFor();
  };
  const old = code.locator(".active .base.range .source").filter({ hasText: "Original line 400" });
  await old.waitFor();
  await pressed("Split");
  await viewMenu(page);
  await setLayout(page, "New only");
  await code.locator(".base").first().waitFor({ state: "detached" });
  await code.focus();
  await page.keyboard.press("x");
  await old.waitFor();
  assert.equal(await page.locator('[data-item="jump"] input').isChecked(), false);
  await page.locator('.file[data-path="emptied"]').click();
  await page.getByText(/All lines removed/).waitFor();
  await file("extra");
  await pressed("New only");
  await pressed("Whole file");
  await code.locator(".head .word").first().waitFor();
  assert.equal(await code.locator(".source").count(), 18);
  assert.equal(await code.locator('[data-side="base"]').count(), 0);
  await code.focus();
  await page.keyboard.press("Alt+ArrowDown");
  const removal = code.locator(".active .removed.before");
  await removal.waitFor();
  assert.equal(await removal.textContent(), "−2");
  await setLayout(page, "Changes only");
  await pressed("Changes only");
  await page.waitForFunction(() => document.querySelectorAll(".code .source").length === 14);
  await code.locator(".removed.before").waitFor();
  await setLayout(page, "Whole file");
  await setLayout(page, "Split");
  await code.locator(".base .word").first().waitFor();
  await setLayout(page, "New only");
  await code.locator(".head .word").first().waitFor();
  assert.equal(await code.locator(".base").count(), 0);
  await page.keyboard.press("u");
  await code.locator(".base .word").first().waitFor();
  await pressed("Split");
  for (const [path, side] of [
    ["retired", "base"],
    ["src/rows.txt", "head"],
  ]) {
    await file(path);
    await pressed("Split");
    const cell = code.locator(`.${side}`).first();
    assert.ok(await cell.evaluate((el) => el.clientWidth >= el.closest(".code").clientWidth));
    assert.equal(await code.locator(".row").first().locator(".number").count(), 1);
  }
  await setLayout(page, "New only");
  await page.locator('[data-item="jump"] .itemLink').click();
  await old.waitFor();
  await pressed("Split");
}

// Whether a field leaves a key to the input method that is composing.
const composing = (el, key) =>
  el.dispatchEvent(
    new KeyboardEvent("keydown", { key, isComposing: true, bubbles: true, cancelable: true }),
  );

// A future daemon can add a setting without this client knowing its key.
async function generatedSettings(page) {
  const declarations = [
    ["switch", false, true, [true, false]],
    ["choice", "First", "Second", ["First", "Second"]],
    ["number", 5, 7, { minimum: 0, maximum: 9 }],
    ["text", "", "g?", "text"],
    ["list", [], ["a\nb"], "strings"],
    ["json", {}, { hello: "world" }, "object"],
    [
      "color",
      "#101010",
      "#abcdef",
      { color: "CSS color", choices: ["Red"], palette: ["Red"], follows: null, transparent: null },
    ],
    ["font", "First", "Second", { font: "font name", choices: ["First", "Second"] }],
  ];
  const settings = declarations.map(([control, value, , accepted], i) => ({
    key: `future.${i}`,
    group: i === 3 ? "Other" : "Examples",
    section: i === 0 ? "Later" : "",
    revision: 0,
    control,
    value,
    accepted,
    default: value,
    layer: "default",
    modified: false,
    label: `Example ${i}`,
    unit: "px",
    description: "Special behaviour",
    aliases: "unfamiliar",
  }));
  settings[6].color_hex = "#101010ff";
  settings[2].rejected = [{ scope: "", value: 999, reason: "Example 2 accepts 0–9" }];
  settings[2].overrides = 1;
  settings[1].separate_reset = "Keeps the assistant connection and provider key.";
  const extra = Array.from({ length: 300 }, (_, i) => ({
    ...settings[0],
    key: `extra.${i}`,
    label: `Extra ${i}`,
    group: "More",
    aliases: "",
  }));
  extra[0].control = null;
  extra[0].layer = "user";
  const find = "**/owner/find_settings";
  const change = "**/owner/change_settings";
  let unreadable = false;
  let slow;
  let stopped = false;
  const read = async (route) => {
    await slow?.promise;
    if (unreadable || stopped) return route.abort();
    return Object.keys(route.request().postDataJSON()).length
      ? route.continue()
      : route.fulfill({ json: { settings: [...settings, ...extra] } });
  };
  let refuse = 0;
  let held;
  let id = 0;
  const write = async (route) => {
    await held?.promise;
    if (stopped) return route.abort();
    if (refuse) return route.fulfill({ status: refuse, json: { error: { message: "Refused" } } });
    id++;
    const changes = [];
    for (const { key, value } of route.request().postDataJSON().changes) {
      const row = settings.find((s) => s.key === key);
      assert.ok(row, key);
      row.layer = value === undefined ? "default" : "user";
      row.value = value ?? row.default;
      if (row.control === "color") row.color_hex = `${row.value}ff`;
      row.modified = value !== undefined;
      row.revision = id;
      changes.push({ key, new: value ?? null, after: row.value });
    }
    return route.fulfill({ json: { id, changes } });
  };
  await page.route(find, read);
  await page.route(change, write);
  const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
  const search = dialog.getByRole("searchbox", { name: "Search settings" });
  const button = (name) => dialog.getByRole("button", { name, exact: true });
  try {
    await page.locator(".top .settingsButton").click();
    const group = (name) => dialog.getByRole("radio", { name });
    await group("Examples 7").waitFor();
    assert.ok(await search.evaluate((el) => el === document.activeElement));
    assert.equal(await dialog.locator(".setting").count(), 7);
    assert.equal(await dialog.locator("h3 ~ .setting legend").textContent(), "Example 0");
    // The groups are one Tab stop, and the arrows choose.
    await page.keyboard.press("Tab");
    // Nothing is modified yet, so that group is passed over. A refused value is not one.
    for (let i = 0; i < 2; i++) await page.keyboard.press("ArrowUp");
    assert.ok(await group("More 299").isChecked());
    // Only the settings scroll. The dialog has nothing below its frame.
    assert.ok(await dialog.evaluate((el) => el.scrollHeight <= el.clientHeight));
    const size = page.viewportSize();
    for (const width of [390, 427]) {
      await page.setViewportSize({ width, height: 600 });
      const crowded = await dialog.locator(".settingsSide").evaluate((side) => {
        const items = [...side.children].filter((el) => el.clientWidth);
        const boxes = items.map((el) => el.getBoundingClientRect());
        return (
          side.querySelector("select").clientWidth < 100 ||
          items.some((el) => el.scrollWidth > el.clientWidth) ||
          boxes.some((a, i) => boxes.slice(i + 1).some((b) => a.bottom > b.top && a.right > b.left))
        );
      });
      assert.ok(!crowded, `Settings at ${width} px`);
    }
    await page.setViewportSize(size);
    await page.locator('[name="settings-group"]:checked').focus();
    await page.keyboard.press("ArrowDown");
    await dialog.getByRole("heading", { name: "Other" }).waitFor();
    assert.equal(await dialog.locator(".setting").count(), 1);
    await page.keyboard.press("q");
    await dialog.waitFor({ state: "detached" });
    await page.locator(".top .settingsButton").click();
    await group("Examples 7").waitFor();
    assert.equal(
      await page
        .locator(".messages")
        .getByText(/not saved/)
        .count(),
      0,
    );
    await search.pressSequentially("g?");
    assert.equal(await search.inputValue(), "g?");
    await search.fill("extra.0");
    assert.equal(await dialog.locator(".setting").count(), 0);
    await search.fill("EXAMPLE special unfamiliar");
    assert.equal(await dialog.locator(".setting").count(), declarations.length);
    await dialog.getByText(/Rejected 999.*accepts 0–9/).waitFor();
    await dialog.getByText("1 repository overrides this.").waitFor();
    // A group narrows the matches, and the next search starts from all of them.
    await group("Other 1").check();
    await dialog.getByText("1 matching setting", { exact: true }).waitFor();
    await search.fill("example special");
    assert.ok(await group("All groups 8").isChecked());
    assert.ok(await group("More 0").isDisabled());
    // A save that fails after the window closed says so, with a way back.
    const text = dialog.getByLabel("Example 3", { exact: true });
    const gear = page.locator(".top .settingsButton");
    const close = async () => {
      await dialog.getByRole("button", { name: /Close/ }).click();
      await dialog.waitFor({ state: "detached" });
    };
    const notSaved = page.locator(".messages > div").filter({ hasText: /not saved|not reset/ });
    stopped = true;
    held = Promise.withResolvers();
    slow = Promise.withResolvers();
    await text.fill("late");
    await close();
    // It says so also when Settings is open again without its list.
    await gear.click();
    held.resolve();
    await notSaved.filter({ hasText: "Example 3 was not saved. Failed to fetch" }).waitFor();
    // The notice stays when the list comes too late, or never.
    await close();
    await gear.click();
    await close();
    slow.resolve();
    assert.equal(await notSaved.count(), 1);
    await notSaved.getByRole("button", { name: "Show" }).click();
    await dialog.getByText("Cannot refresh settings.").waitFor();
    await close();
    assert.equal(await notSaved.count(), 1);
    stopped = false;
    await notSaved.getByRole("button", { name: "Show" }).click();
    await dialog.getByRole("alert").filter({ hasText: "Current value" }).waitFor();
    assert.equal(await notSaved.count(), 0);
    assert.equal(await text.inputValue(), "late");
    await search.fill("future.0");
    const unsaved = dialog.getByRole("status").filter({ hasText: "Not saved: Example 3" });
    await unsaved.waitFor();
    // It stays in sight, also when the failed row is a scroll away.
    await search.fill("special");
    await dialog.locator(".setting").nth(200).waitFor();
    await dialog.locator(".setting").last().scrollIntoViewIfNeeded();
    const [frame, strip] = [await dialog.boundingBox(), await unsaved.boundingBox()];
    assert.ok(strip.y > frame.y && strip.y + strip.height < frame.y + frame.height);
    await unsaved.getByRole("button").click();
    assert.ok(await search.evaluate((el) => el === document.activeElement));
    await button("Retry").click();
    await dialog.locator(".modified").waitFor();
    assert.equal(await dialog.getByRole("alert").count(), 0);
    assert.equal(settings[3].value, "late");
    assert.ok(await text.evaluate((el) => el === document.activeElement));
    await search.fill("unfamiliar");
    async function reopen() {
      await page.keyboard.press("Escape");
      await dialog.waitFor({ state: "detached" });
      await page.locator(".top .settingsButton").click();
      await search.fill("unfamiliar");
    }
    // An address in use that config.toml does not say is saved when it is typed again.
    settings[3].kept = true;
    await reopen();
    const again = page.waitForRequest(change);
    for (const key of ["End", "x", "Backspace", "Tab"]) await text.press(key);
    assert.deepEqual((await again).postDataJSON().changes[0].value, "late");
    settings[3].kept = undefined;
    await reopen();
    for (const [i, [kind]] of declarations.entries()) {
      const row = dialog.getByRole("group", { name: `Example ${i}`, exact: true });
      const control = row.getByLabel(`Example ${i}`, { exact: true });
      const input = kind === "list" ? row.getByLabel(`Example ${i} 1`, { exact: true }) : control;
      const refused = { list: "bad", text: "bad", json: '{"n":1}', number: "8", color: "invalid" }[
        kind
      ];
      async function edit() {
        const value = declarations[i][2];
        if (kind === "choice" || kind === "font") return control.selectOption(value);
        if (kind === "switch") return control.press("Space");
        if (kind === "list" && refuse) await row.getByRole("button", { name: "Add item" }).click();
        if (kind === "color" && !refuse) return row.getByLabel(`Pick Example ${i}`).fill(value);
        await input.fill(
          refuse ? refused : kind === "json" ? JSON.stringify(value) : String(value),
        );
        if (refuse) await input.press("Tab");
        else await reopen();
      }
      if (kind === "number") {
        for (const text of ["10", "-7", "7e0", "3.0000000000000001", ""]) {
          await control.fill("");
          await control.pressSequentially(text);
          await control.press("Enter");
          await row.getByText("Enter a whole number from 0 to 9.").waitFor();
          assert.equal(await control.inputValue(), text);
          assert.ok(await control.evaluate((el) => el === document.activeElement));
          await row.getByRole("button", { name: "Use current" }).click();
          assert.equal(await control.inputValue(), "5");
        }
        assert.ok(await control.evaluate(composing, "ArrowUp"));
        await control.press("ArrowUp");
        await row.getByText("Modified").waitFor();
        assert.equal(settings[i].value, 6);
        // Leaving the field does not submit again what an arrow already did.
        await control.pressSequentially("0");
        await control.fill("7");
        const before = id;
        await control.press("ArrowUp");
        await row.getByRole("button", { name: "Reset" }).click({ trial: true });
        await control.press("Tab");
        await control.press("ArrowDown");
        await control.press("ArrowDown");
        await row.getByRole("button", { name: "Reset" }).click({ trial: true });
        assert.equal(settings[i].value, 6);
        assert.equal(id, before + 3);
        // Typing what the field held before the arrow is a change too.
        await control.fill("7");
        await control.press("ArrowUp");
        await control.fill("6");
        await control.press("Tab");
        await row.getByRole("button", { name: "Reset" }).click({ trial: true });
        assert.equal(settings[i].value, 6);
        // Closing submits the field, so a refusal has to be told outside it,
        // until the window that shows it is open again.
        await control.fill("10");
        await page.keyboard.press("Escape");
        const told = page.locator(".messages").getByText("Example 2 was not saved. Enter");
        await told.waitFor();
        await reopen();
        await told.waitFor({ state: "detached" });
        await row.getByRole("button", { name: "Use current" }).click();
        assert.equal(await control.inputValue(), "6");
      }
      if (kind === "json") {
        await control.fill("secret");
        await reopen();
        await row.getByText("Enter a valid JSON object.").waitFor();
        assert.equal(
          await page
            .locator(".messages")
            .getByText(/secret/)
            .count(),
          0,
        );
        assert.equal(await row.getByText(/secret/).count(), 0);
      }
      refuse = 400;
      await edit();
      await row.getByText("Refused").waitFor();
      if (refused) assert.equal(await input.inputValue(), refused);
      refuse = 0;
      if (refused) await edit();
      else await row.getByRole("button", { name: "Retry" }).click();
      await row.getByText("Modified").waitFor();
      assert.deepEqual(settings[i].value, declarations[i][2]);
    }
    // What was saved stays, although the settings cannot be read again.
    unreadable = true;
    const count = dialog.getByLabel("Example 2", { exact: true });
    await count.fill("8");
    await count.press("Enter");
    await dialog.getByText("Cannot refresh settings.").waitFor();
    assert.equal(await count.inputValue(), "8");
    const paint = dialog.getByRole("group", { name: "Example 6" });
    const [picker, typed] = ["Pick Example 6", "Example 6"].map((name) =>
      paint.getByLabel(name, { exact: true }),
    );
    await typed.fill("rgb(255, 240, 0)");
    await typed.press("Enter");
    await page.waitForFunction((el) => el.value === "#fff000", await picker.elementHandle());
    await typed.fill("Red");
    await typed.press("Enter");
    await page.waitForFunction((el) => el.value === "#ff8996", await picker.elementHandle());
    await picker.fill("#101010");
    await paint.getByText("Modified").waitFor({ state: "detached" });
    assert.equal(await picker.inputValue(), "#101010");
    unreadable = false;
    await button("Retry").click();
    await dialog.getByRole("alert").waitFor({ state: "detached" });
    assert.ok(await search.evaluate((el) => el === document.activeElement));
    const first = dialog.getByRole("group", { name: "Example 0" });
    await first.getByRole("button", { name: "Reset" }).click();
    await first.getByText("Modified").waitFor({ state: "detached" });
    assert.equal(settings[0].value, false);
    // Whether another writer made the same change is unknown until it is read.
    await first.getByRole("checkbox").press("Space");
    await first.getByText("Modified").waitFor();
    settings[0].value = false;
    settings[0].modified = false;
    await reopen();
    await first.getByText("Off", { exact: true }).waitFor();
    refuse = 409;
    unreadable = true;
    await first.getByRole("button", { name: "Reset" }).click();
    await first.getByText("Refused").waitFor();
    refuse = 0;
    unreadable = false;
    await first.getByRole("button", { name: "Use mine" }).click();
    await first.getByRole("alert").waitFor({ state: "detached" });
    await search.fill("future.2");
    assert.equal(
      await dialog.getByText("Keeps the assistant connection and provider key.").count(),
      2,
    );
    refuse = 400;
    const refused = notSaved.filter({ hasText: "Settings were not reset. Refused" });
    const refuseReset = async (name, reopened) => {
      held = Promise.withResolvers();
      await button(name).click();
      await close();
      if (reopened) {
        // Not before the click: a save still reading keeps the button disabled.
        slow = Promise.withResolvers();
        await gear.click();
      }
      const answer = page.waitForResponse(change);
      held.resolve();
      await (await answer).finished();
      await refused.waitFor();
      if (reopened) await close();
    };
    // It is told also while Settings is open without its list.
    await refuseReset("Reset all settings", true);
    slow.resolve();
    // What was dismissed does not keep the next notice.
    await refused.getByRole("button", { name: "Dismiss" }).click();
    for (let i = 0; i < 2; i++) {
      await gear.click();
      await search.fill("future.2");
      await refuseReset("Reset examples");
    }
    refuse = 0;
    await gear.click();
    await search.fill("future.2");
    // No row shows this one, so its notice stays until they are reset.
    await button("Reset examples").click({ trial: true });
    assert.equal(await notSaved.count(), 1);
    refuse = 400;
    await button("Reset examples").click();
    await dialog.getByRole("alert").filter({ hasText: "Settings were not reset." }).waitFor();
    refuse = 0;
    // The button that was pressed is still there. Another way to send the reset
    // again could undo what is changed after the refusal.
    assert.equal(await button("Retry").count(), 0);
    await button("Reset examples").click();
    await dialog.locator(".modified").waitFor({ state: "detached" });
    await notSaved.waitFor({ state: "detached" });
    assert.equal(settings[3].value, "g?");
    await button("Reset all settings").click();
    await dialog.locator("button:disabled").filter({ hasText: "Reset all settings" }).waitFor();
    await search.fill("unfamiliar");
    assert.equal(settings[1].value, "Second");
    await dialog
      .getByRole("group", { name: "Example 1" })
      .getByRole("button", { name: "Reset" })
      .click();
    await dialog.locator(".modified").waitFor({ state: "detached" });
    assert.deepEqual(
      settings.map((s) => s.value),
      declarations.map(([, value]) => value),
    );
    await search.fill("");
    await close();
    assert.equal(await notSaved.count(), 0);
  } finally {
    await page.unroute(find, read);
    await page.unroute(change, write);
  }
}

async function outsideEdits(page, env, config) {
  const dir =
    process.platform === "darwin"
      ? join(env.HOME, "Library/Application Support")
      : env.XDG_CONFIG_HOME;
  const file = join(dir, "review-master", "config.toml");
  config("set", 'editor.command=["editor","old"]');
  const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
  const search = dialog.getByRole("searchbox");
  await page.locator(".top .settingsButton").click();
  await search.fill("editor.command");
  const argument = dialog.getByLabel("Editor command 2", { exact: true });
  await argument.fill("draft");
  config("set", 'editor.command=["different-editor","new","extra"]');
  await argument.press("Tab");
  await dialog.getByRole("alert").filter({ hasText: "different-editor" }).waitFor();
  assert.equal(await argument.inputValue(), "draft");
  await dialog.getByRole("button", { name: "Use current" }).click();
  assert.equal(await argument.inputValue(), "new");
  assert.equal(await dialog.getByLabel("Editor command 3", { exact: true }).inputValue(), "extra");
  await dialog.getByRole("button", { name: "Reset Editor command" }).click();
  await dialog.locator(".modified").waitFor({ state: "detached" });

  await search.fill("assistant.model");
  const model = dialog.getByLabel("Model", { exact: true });
  await model.fill("x");
  await model.fill("");
  await model.press("Tab");
  config("set", "assistant.model=outside");
  await dialog.locator(".modified").waitFor();
  assert.equal(await model.inputValue(), "outside");
  const revert = async () => {
    await model.press("End");
    await model.press("x");
    await model.press("Backspace");
    await model.press("Tab");
  };
  const submit = async (text) => {
    await model.fill(text);
    await model.press("Tab");
  };
  const reset = dialog.getByRole("button", {
    name: "Reset assistant",
    exact: true,
  });
  for (const outside of [false, true]) {
    const saved = Promise.withResolvers();
    const release = Promise.withResolvers();
    const sent = [];
    const change = "**/owner/change_settings";
    const delayFirst = async (route) => {
      sent.push(route.request().postDataJSON().changes[0].value);
      if (sent.length > 1) return route.continue();
      const response = await route.fetch();
      saved.resolve();
      await release.promise;
      await route.fulfill({ response });
    };
    await page.route(change, delayFirst);
    try {
      await submit("first");
      await saved.promise;
      await submit("second");
      await submit("third");
      await revert();
      if (outside) config("set", "assistant.model=newer");
    } finally {
      release.resolve();
    }
    if (outside) {
      await dialog.getByRole("alert").filter({ hasText: "newer" }).waitFor();
      await revert();
      assert.equal(await model.inputValue(), "third");
      await dialog.getByRole("button", { name: "Use mine" }).click();
      await dialog.getByRole("alert").waitFor({ state: "detached" });
    }
    await reset.click({ trial: true });
    await page.unroute(change, delayFirst);
    assert.deepEqual(sent, outside ? ["first", "third", "third"] : ["first", "third"]);
    assert.equal(await model.inputValue(), "third");
    assert.equal(await dialog.getByRole("alert").count(), 0);
    await reset.click();
    await dialog.locator(".modified").waitFor({ state: "detached" });
  }
  // Both writers chose the same value, so there is nothing to ask.
  await model.fill("identical");
  config("set", "assistant.model=identical");
  await model.press("Tab");
  await dialog.locator(".modified").waitFor();
  await reset.click({ trial: true });
  assert.equal(await dialog.getByRole("alert").count(), 0);
  await reset.click();
  await dialog.locator(".modified").waitFor({ state: "detached" });
  // So too when another change overtakes the read that finds the values equal.
  await model.fill("identical");
  config("set", "assistant.model=identical");
  await dialog.locator(".modified").waitFor();
  const find = "**/owner/find_settings";
  const list = (request) => request.url().endsWith("/find_settings") && request.postData() === "{}";
  const overtaken = Promise.withResolvers();
  const hold = async (route) => {
    await overtaken.promise;
    await route.continue();
  };
  await page.route(find, hold, { times: 1 });
  await Promise.all([page.waitForRequest(list), model.press("Tab")]);
  const newer = page.waitForRequest(list);
  config("set", "assistant.fast_model=other");
  await newer;
  overtaken.resolve();
  await reset.click({ trial: true });
  assert.equal(await dialog.getByRole("alert").count(), 0);
  await reset.click();
  await dialog.locator(".modified").waitFor({ state: "detached" });
  // And when the window closes before the save is answered.
  const change = "**/owner/change_settings";
  const closed = Promise.withResolvers();
  const holdChange = async (route) => {
    await closed.promise;
    await route.continue();
  };
  await page.route(change, holdChange, { times: 1 });
  await model.fill("identical");
  config("set", "assistant.model=identical");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  const answer = page.waitForResponse(change);
  closed.resolve();
  assert.equal((await answer).status(), 409);
  await page.locator(".top .settingsButton").click();
  await search.fill("assistant.model");
  await reset.click({ trial: true });
  assert.equal(await dialog.getByRole("alert").count(), 0);
  assert.equal(await page.locator(".messages").getByText("Model was not saved").count(), 0);
  // What is typed after a value that both chose goes on from it.
  const answered = Promise.withResolvers();
  await page.route(
    change,
    async (route) => {
      const response = await route.fetch();
      await answered.promise;
      await route.fulfill({ response });
    },
    { times: 1 },
  );
  await model.fill("both");
  config("set", "assistant.model=both");
  await submit("both");
  await submit("next");
  answered.resolve();
  await reset.click({ trial: true });
  assert.equal(await dialog.getByRole("alert").count(), 0);
  assert.match(config("get", "assistant.model"), /next/);
  // A conflict ends once the other writer chooses the same value too.
  await model.fill("mine");
  config("set", "assistant.model=theirs");
  await model.press("Tab");
  await dialog.getByRole("alert").filter({ hasText: "theirs" }).waitFor();
  // The field gets the focus of the button that goes, without scrolling to it.
  // It takes none from where the person has gone on to.
  await search.fill("");
  await dialog.getByRole("radio", { name: /^Assistant/ }).check();
  await dialog.getByRole("button", { name: "Use mine" }).focus();
  const rows = dialog.locator(".settings");
  const away = await rows.evaluate((el) => {
    el.scrollTop = el.scrollHeight;
    return el.scrollTop;
  });
  assert.ok(away > 500, `scrolled ${away} px`);
  config("set", "assistant.model=mine");
  await dialog.getByRole("alert").waitFor({ state: "detached" });
  assert.equal(await model.inputValue(), "mine");
  assert.ok(await model.evaluate((el) => el === document.activeElement));
  assert.ok((await rows.evaluate((el) => el.scrollTop)) > 500);
  await search.fill("assistant.model");
  await model.fill("again");
  config("set", "assistant.model=theirs");
  await model.press("Tab");
  await dialog.getByRole("button", { name: "Use mine" }).focus();
  await search.focus();
  config("set", "assistant.model=again");
  await dialog.getByRole("alert").waitFor({ state: "detached" });
  assert.ok(await search.evaluate((el) => el === document.activeElement));
  // The default that another writer saved is not a reset.
  const reached = Promise.withResolvers();
  await page.route(
    change,
    async (route) => {
      await reached.promise;
      await route.continue();
    },
    { times: 1 },
  );
  const undo = dialog.getByRole("button", { name: "Reset Model" });
  await undo.click();
  config("set", "assistant.model=");
  reached.resolve();
  await dialog.getByRole("button", { name: "Use mine" }).click();
  await undo.waitFor({ state: "detached" });
  config("set", "assistant.model=alpha\nbeta");
  await dialog.locator(".modified").waitFor();
  assert.equal(await model.inputValue(), "alpha\nbeta");
  await model.press("Control+End");
  await model.press("Shift+Enter");
  await model.press("x");
  assert.ok(await model.evaluate(composing, "Enter"));
  await model.press("Enter");
  await reset.click({ trial: true });
  assert.ok(await model.evaluate((el) => el === document.activeElement));
  assert.match(config("get", "assistant.model"), /alpha(\n|\\n)beta(\n|\\n)x/);
  await reset.click();
  await dialog.locator(".modified").waitFor({ state: "detached" });
  // An option set removed elsewhere takes no unsaved text with it.
  config("set", 'options.sets.apple={"options":[{"id":"a","label":"A"}]}');
  await search.fill("options.sets");
  const set = dialog.getByLabel("Option set: Apple", { exact: true });
  const draft = '{"options":[{"id":"b","label":"B"}]}';
  await set.fill(draft);
  const order = await dialog.locator(".setting legend").allTextContents();
  assert.ok(order.length > 1);
  config("unset", "options.sets.apple");
  await dialog.locator(".modified").waitFor({ state: "detached" });
  assert.equal(await set.inputValue(), draft);
  assert.ok(await set.evaluate((el) => el === document.activeElement));
  assert.deepEqual(await dialog.locator(".setting legend").allTextContents(), order);
  await set.press("Tab");
  await dialog.getByRole("button", { name: "Use mine" }).click();
  await dialog.locator(".modified").waitFor();
  await set.fill("{}");
  config("unset", "options.sets.apple");
  await dialog.locator(".modified").waitFor({ state: "detached" });
  await set.press("Tab");
  await dialog.getByRole("button", { name: "Use current" }).click();
  await set.waitFor({ state: "detached" });
  assert.ok(await search.evaluate((el) => el === document.activeElement));
  await search.fill("viewer.usage_rows");
  // The pinned-list phases already saved the default in this file.
  config("set", "viewer.usage_rows=16");
  await dialog.locator(".modified").waitFor();
  const original = readFileSync(file, "utf8");
  const invalid = original.replace(/(usage_rows\s*=\s*)16/, (_, key) => `${key}99`);
  assert.notEqual(invalid, original);
  try {
    const warning = dialog.getByText(/Rejected 99.*2–30/);
    writeFileSync(file, invalid);
    await warning.waitFor();
    assert.equal(await dialog.getByLabel("Usage rows", { exact: true }).inputValue(), "8");
    writeFileSync(file, original);
    await warning.waitFor({ state: "detached" });
    // A pane's size has no field here, but its mistake is told.
    writeFileSync(file, `viewer.panel_width = -20\n${original}`);
    await dialog.getByRole("button", { name: "viewer.panel_width" }).click();
    await dialog.getByText(/Rejected -20.*0–2000/).waitFor();
    // A line that names no setting is told here and at the gear, and stays.
    writeFileSync(file, `viewer.usage_row = 5\n${original}`);
    await dialog
      .getByText(/line 1: viewer.usage_row is not a setting.*viewer.usage_rows\?/)
      .waitFor();
    await page.locator(".top .settingsButton[title='Part of config.toml has no effect']").waitFor();
    config("set", "viewer.usage_rows=17");
    assert.match(readFileSync(file, "utf8"), /^viewer.usage_row = 5$/m);
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "detached" });
    // The start page has it too. No filter hides it, and it is no changed setting.
    const light = 'viewer.light_colors.strng = "red"\nviewer.light_colors.string = "nope"\n';
    writeFileSync(file, `viewer.usage_row = 5\nviewer.panel_width = -20\n${light}${original}`);
    await page.keyboard.press("Shift+l");
    await page
      .locator(".launcher .settingsButton[title='Part of config.toml has no effect']")
      .click();
    const ignored = dialog.getByText(/viewer.usage_row is not a setting/);
    // The list at the top says which line it is, and the setting which value.
    await dialog.getByText(/^config.toml line 2: viewer.panel_width accepts/).waitFor();
    await dialog.getByText(/Rejected -20. viewer.panel_width accepts/).waitFor();
    const changed = dialog.getByRole("radio", { name: /^Modified/ });
    await changed.check();
    await ignored.waitFor();
    const rows = await dialog.locator(".setting").count();
    assert.equal(await dialog.locator(".setting .modified").count(), rows);
    const listed = (await changed.locator("xpath=..").textContent()).match(/\d+/)[0];
    assert.equal(Number(listed), rows);
    // Without a light scheme its colours are not listed, but a mistake in one is.
    await dialog.getByText(/line 3: .*strng.*Did you mean viewer.light_colors.string\?/).waitFor();
    await dialog.getByRole("button", { name: "viewer.light_colors.string", exact: true }).click();
    const lightString = dialog.getByRole("group", { name: "Strings (light)", exact: true });
    await lightString.getByText(/Rejected "nope"/).waitFor();
    assert.equal(await dialog.locator(".setting").count(), 1);
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "detached" });
    await page.getByRole("button", { name: "Back to code" }).click();
    await page.locator(".top .settingsButton").click();
    await search.fill("viewer.panel_width");
    writeFileSync(file, original);
    await page.locator(".top .settingsButton[title='Settings']").waitFor();
    await dialog.getByText("0 matching settings").waitFor();
    await search.fill("viewer.usage_rows");
  } finally {
    writeFileSync(file, original);
    config("unset", "viewer.usage_rows");
  }
  await dialog.locator(".modified").waitFor({ state: "detached" });
  // The address can hold a private path, so the notice leaves it out.
  config("set", "assistant.address=http://example.invalid/private");
  config("unset", "assistant.address");
  const notice = page.locator(".messages > div").filter({ hasText: "changed Address" });
  await notice.waitFor();
  assert.doesNotMatch(await notice.textContent(), /→|private/);
  // Steps in a field leave one notice, and a change from elsewhere has its own.
  const steps = page.locator(".messages > div").filter({ hasText: "changed Usage rows" });
  const own = steps.filter({ hasText: /^You / });
  const usage = dialog.getByLabel("Usage rows", { exact: true });
  await usage.focus();
  for (const value of [9, 10, 11]) {
    await page.keyboard.press("ArrowUp");
    await own.filter({ hasText: `→ ${value}` }).waitFor();
  }
  assert.equal(await own.count(), 1);
  assert.ok((await steps.count()) > 1);
  // A value has the words that it has here.
  const told = (text) => page.locator(".messages > div").getByText(text).waitFor();
  await search.fill("viewer.wrap_lines");
  const wrap = dialog.getByLabel("Wrap long lines", { exact: true });
  await wrap.check();
  await told(/^You changed Wrap long lines → on$/);
  await wrap.uncheck();
  await told(/^You changed Wrap long lines → off$/);
  config("set", "viewer.default_layout=changes_only");
  await told(/ changed Default layout → Changes only$/);
  config("unset", "viewer.default_layout");
  await dialog.getByRole("button", { name: /Close/ }).click();
  // It fades for a moment, and the next phase opens Settings again.
  await dialog.waitFor({ state: "detached" });
  // Its Undo takes back the last step.
  await own.getByRole("button", { name: "Undo" }).click();
  await own.filter({ hasText: "→ 10" }).waitFor();
  config("unset", "viewer.usage_rows");
}

async function diffAppearance(page) {
  const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
  const added = dialog.getByLabel("Added lines", { exact: true });
  const deleted = dialog.getByLabel("Deleted lines", { exact: true });
  const signs = [/^\+ on added/, /^− on deleted/].map((name) => dialog.getByLabel(name));
  const hidden = (names) =>
    page.waitForFunction((names) => document.documentElement.dataset.hide === names, names);
  const read = () =>
    page.evaluate(() =>
      ["head", "base"].map((side) => {
        const cell = document.querySelector(`.code .${side} .word`).closest(".cell");
        const background = (selector) =>
          getComputedStyle(cell.querySelector(selector)).backgroundColor;
        return [
          getComputedStyle(cell).backgroundColor,
          background(".number"),
          background(".word"),
          getComputedStyle(cell.querySelector(".sign")).color,
        ];
      }),
    );
  await page.locator(".code .base .word").first().waitFor();
  const original = await read();
  // The colours and the signs are in two groups. This finds both.
  const open = async () => {
    await page.locator(".top .settingsButton").click();
    await dialog.getByRole("searchbox").fill("comparisons");
    // The sample stays in a search that finds a colour.
    await dialog.locator(".appearancePreview").waitFor();
  };
  const close = async () => {
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "detached" });
  };
  const reset = dialog.getByRole("button", { name: "Reset colors", exact: true });
  // The pickers show what the page paints, so they follow it.
  const picked = (name, value) =>
    page.waitForFunction(
      ([name, value]) => document.querySelector(`[aria-label="Pick ${name}"]`).value === value,
      [name, value],
    );
  await open();
  // A fill here would cover the tint of a changed line that ends on the same pixel.
  const number = dialog.locator(".appearancePreview .cell:not(.head, .base) .number").first();
  assert.equal(
    await number.evaluate((el) => getComputedStyle(el).backgroundColor),
    "rgba(0, 0, 0, 0)",
  );
  assert.equal(await added.inputValue(), "Green");
  assert.equal(await deleted.inputValue(), "Red");
  for (const sign of signs) assert.ok(await sign.isChecked());
  const picker = dialog.getByLabel("Pick Added lines", { exact: true });
  const line = dialog.getByRole("group", { name: "Added lines", exact: true });
  const underline = dialog.getByRole("group", { name: "Added underline", exact: true });
  const swatch = underline.getByLabel("Pick Added underline");
  const originalColor = await picker.inputValue();
  await added.focus();
  await page.keyboard.press("Tab");
  assert.ok(await picker.evaluate((e) => e === document.activeElement));
  await picker.fill("#aabbcc");
  await line.getByText("Modified").waitFor();
  await picked("Added underline", "#aabbcc");
  await swatch.fill("#112233");
  await underline.getByText("Modified").waitFor();
  // The scheme says that they are on top, and takes them all back until Undo.
  await dialog.getByRole("searchbox").fill("color scheme");
  await dialog.getByText("2 colors of your own are on top.").waitFor();
  await dialog.getByRole("button", { name: "Follow scheme for all colors" }).click();
  await dialog.getByText("of your own").waitFor({ state: "detached" });
  // What was changed is a group of its own. One that is reset there stays for now.
  await dialog.getByRole("searchbox").fill("");
  const everything = dialog.getByRole("radio", { name: /^Modified/ });
  const others = Number((await everything.locator("xpath=..").textContent()).match(/\d+/)[0]);
  await close();
  const both = page
    .locator(".appearanceNotice")
    .filter({ hasText: /Added lines.*Added underline/ });
  await both.getByRole("button", { name: "Undo" }).click();
  await page.locator(".top .settingsButton").click();
  await everything
    .locator("xpath=..")
    .getByText(String(others + 2), { exact: true })
    .waitFor();
  await everything.check();
  assert.equal(await dialog.locator(".setting .modified").count(), others + 2);
  assert.equal(await dialog.locator(".setting").count(), others + 2);
  await underline.getByRole("button", { name: /^Follow line/ }).click();
  await underline.getByText("Modified").waitFor({ state: "detached" });
  assert.equal(await dialog.locator(".setting").count(), others + 2);
  await swatch.fill("#112233");
  await underline.getByText("Modified").waitFor();
  await dialog.getByRole("searchbox").fill("comparisons");
  await dialog
    .getByRole("button", { name: "Follow line for Added underline", exact: true })
    .click();
  await underline.getByText("Modified").waitFor({ state: "detached" });
  await picked("Added underline", "#aabbcc");
  await dialog.getByRole("button", { name: "Follow scheme for Added lines", exact: true }).click();
  await line.getByText("Modified").waitFor({ state: "detached" });
  await picked("Added lines", originalColor);
  await picked("Added underline", originalColor);
  await added.fill("Red");
  await deleted.fill("Green");
  // Each sign has a setting of its own.
  await signs[1].uncheck();
  await hidden("deleted_sign");
  assert.deepEqual(
    (await read()).map((side) => side[3] === "rgba(0, 0, 0, 0)"),
    [false, true],
  );
  await signs[0].uncheck();
  await hidden("added_sign deleted_sign");
  const changed = await read();
  for (const [i, side] of changed.entries()) {
    assert.deepEqual(side.slice(0, 3), original[1 - i].slice(0, 3));
    assert.equal(side[3], "rgba(0, 0, 0, 0)");
  }
  for (const sign of signs) await sign.check();
  await reset.click();
  await hidden("");
  // This one has the color of its line, once the page has it.
  await picked("Added underline", originalColor);
  assert.deepEqual(await read(), original);
  const release = Promise.withResolvers();
  await page.route(
    "**/owner/change_settings",
    async (route) => {
      await release.promise;
      await route.continue();
    },
    { times: 1 },
  );
  try {
    await added.fill("#113355");
    await added.press("Enter");
    await added.fill("#cf");
  } finally {
    release.resolve();
  }
  await picked("Added lines", "#113355");
  assert.equal(await added.inputValue(), "#cf");
  assert.ok(await added.evaluate((el) => document.activeElement === el));
  await added.fill("rgb(100%, 0, 0)");
  await added.press("Enter");
  await picked("Added lines", "#ff0000");
  assert.equal(await added.inputValue(), "rgb(100%, 0, 0)");
  const red = await read();
  assert.notEqual(red[0][0], "rgba(0, 0, 0, 0)");
  await dialog.getByLabel("Added line tint", { exact: true }).selectOption("Off");
  await dialog.getByLabel("Deleted line tint", { exact: true }).selectOption("Faint");
  await page.waitForFunction(
    ([head, base]) => {
      const bg = (side) =>
        getComputedStyle(document.querySelector(`.code .${side} .word`).closest(".cell"))
          .backgroundColor;
      return bg("head") !== head && bg("base") !== base;
    },
    red.map((side) => side[0]),
  );
  await reset.click();
  // A pending reset shows the default in the input before the reader repaints.
  await page.waitForFunction(
    (bg) =>
      getComputedStyle(document.querySelector(".code .head .word").closest(".cell"))
        .backgroundColor === bg,
    original[0][0],
  );
  assert.deepEqual(await read(), original);
  await close();
  const word = ".code .head .word";
  const readWord = (selector) =>
    page
      .locator(selector)
      .first()
      .evaluate((el) => {
        const { color, backgroundColor, boxShadow } = getComputedStyle(el);
        return { color, backgroundColor, boxShadow };
      });
  for (const mode of ["Unified", "Split", "New only"]) {
    await setLayout(page, mode);
    await page.locator(word).first().waitFor();
    const before = await readWord(word);
    await open();
    await dialog.getByLabel("Added word highlight", { exact: true }).selectOption("Faint");
    await page.waitForFunction(
      ([selector, bg]) => getComputedStyle(document.querySelector(selector)).backgroundColor !== bg,
      [word, before.backgroundColor],
    );
    await dialog.getByLabel("Keep syntax colors on added words", { exact: true }).check();
    const hex = dialog.getByLabel("Pick added underline");
    await hex.fill("#123abc");
    await hex.press("Tab");
    await page.waitForFunction(
      (selector) =>
        getComputedStyle(document.querySelector(selector)).boxShadow.includes("18, 58, 188"),
      word,
    );
    const after = await readWord(word);
    const sample = await readWord(".appearancePreview .head .word");
    assert.notEqual(before.color, after.color);

    assert.equal(after.backgroundColor, sample.backgroundColor);
    assert.equal(after.boxShadow, sample.boxShadow);
    if (mode === "Unified") {
      const base = ".code .base .word";
      const old = await readWord(base);
      const highlight = dialog.getByLabel("Deleted word highlight color", { exact: true });
      await highlight.fill("rgb(20 60 110)");
      await highlight.press("Enter");
      await page.waitForFunction(
        ([selector, bg]) =>
          getComputedStyle(document.querySelector(selector)).backgroundColor !== bg,
        [base, old.backgroundColor],
      );
      await dialog.getByLabel("Deleted word highlight", { exact: true }).selectOption("Off");
      await dialog
        .getByRole("group", { name: "Deleted underline" })
        .getByRole("button", { name: "Off" })
        .click();
      // The picker of a color that is off has the one of its line.
      await picked(
        "Deleted underline",
        await dialog.getByLabel("Pick Deleted lines", { exact: true }).inputValue(),
      );
      await page.waitForFunction((selector) => {
        const style = getComputedStyle(document.querySelector(selector));
        return (
          style.backgroundColor === "rgba(0, 0, 0, 0)" &&
          style.boxShadow.includes("rgba(0, 0, 0, 0)")
        );
      }, base);
      assert.deepEqual(await readWord(word), after);
    }
    await reset.click();
    await page.waitForFunction(
      ([selector, shadow]) =>
        getComputedStyle(document.querySelector(selector)).boxShadow === shadow,
      [word, before.boxShadow],
    );
    assert.deepEqual(await readWord(word), before);
    await close();
  }
  await setLayout(page, "Unified");
}

// Exercise the same packaged font files and preferences in both readers.
// Give every colour of the scheme its own value at once, as an agent would.
// The sets of file icons and where their colors come from.
async function fileIcons(page, config) {
  const sheet = page.locator(".fileSymbols");
  const fetched = new Set();
  const listen = (request) => fetched.add(/\/assets\/([a-z]+)-/.exec(request.url())?.[1]);
  page.on("request", listen);
  const settled = (icon, expected, same = true) =>
    page.waitForFunction(
      ([icon, expected, same]) => {
        const all = [...document.querySelectorAll(`#file-icon-${icon} [fill]`)];
        const found = all.map((el) => el.getAttribute("fill")).join(" | ");
        return all.length && (found === expected) === same;
      },
      [icon, expected.join(" | "), same],
    );
  const rust = page.locator('.file[data-path="src/plan.rs"] .treeIcon use');

  // Symbols in the colors of One Dark are the default.
  await settled("rust", ["var(--number)"]);
  config("set", "viewer.file_icons=Material");
  // The kinds and the folders have drawings of this set, in the colors of the scheme.
  await page.locator('.file[data-path="src"] use[href="#file-icon-folder-src"]').waitFor();
  await settled("python", ["var(--function)", "var(--amber)"]);
  assert.ok(await rust.evaluate((el) => el.getBBox().width > 0));
  assert.equal(await sheet.count(), 1);
  // Another scheme has other colors near them, at once.
  config("set", "viewer.color_scheme=GitHub Dark");
  await settled("rust", ["var(--red)"]);
  config("unset", "viewer.color_scheme");
  await settled("rust", ["var(--number)"]);
  // So has a color that a person set.
  config("set", "viewer.colors.number=#3060ff");
  await settled("rust", ["var(--number)"], false);
  config("unset", "viewer.colors.number");
  config("set", "viewer.file_icon_colors=Original");
  await settled("python", ["#0288d1", "#fdd835"]);
  // Two tones of one color stay apart.
  config("set", "viewer.file_icon_colors=Plain");
  await settled("python", ["var(--muted)", "color-mix(in oklab, var(--muted) 45%, var(--panel))"]);
  config("set", "viewer.file_icons=None");
  await sheet.waitFor({ state: "detached" });
  assert.equal(await page.locator(".treeIcon").count(), 0);
  // The name of a file stays as far to the right as that of a folder.
  const left = (path) =>
    page
      .locator(`.file[data-path="${path}"] .cut`)
      .evaluate((el) => el.getBoundingClientRect().left);
  assert.ok((await left("src/plan.rs")) > (await left("src")));
  config("unset", "viewer.file_icons");
  config("unset", "viewer.file_icon_colors");
  await settled("rust", ["var(--number)"]);
  page.off("request", listen);
  const sets = ["symbols", "material", "catppuccin", "seti", "outline"];
  assert.deepEqual(
    sets.filter((name) => fetched.has(name)),
    ["material"],
  );
}

async function schemeColors(page, config) {
  const colors = JSON.parse(config("schema"))
    .settings.filter((s) => s.key.startsWith("viewer.colors."))
    .map(({ key, accepted }, i) => {
      const n = i + 1;
      const value = `#${[n * 4, 255 - n * 4, n].map((v) => v.toString(16).padStart(2, "0")).join("")}`;
      return { key, name: accepted.property, value, rgb: `rgb(${n * 4}, ${255 - n * 4}, ${n})` };
    });
  assert.ok(colors.length > 50);
  const settled = (theme, overridden, among = colors) =>
    page.waitForFunction(
      ([theme, colors, overridden]) => {
        const root = document.documentElement;
        const painted = getComputedStyle(root);
        return (
          root.dataset.theme === theme &&
          colors.every(
            ({ name, value }) =>
              painted.getPropertyValue(`--${name}`).startsWith(value) === overridden,
          )
        );
      },
      [theme, among, overridden],
    );
  const background = () =>
    page.evaluate(() => getComputedStyle(document.querySelector(".canvas")).backgroundColor);
  const original = await background();
  // Menus and check boxes, which the browser draws, go by the background.
  const drawn = () => page.evaluate(() => getComputedStyle(document.documentElement).colorScheme);
  assert.equal(await drawn(), "dark");
  const changes = colors.map(({ key, value }) => ({ key, value }));
  config("set", "--changes", JSON.stringify(changes));
  await settled("One Dark", true);
  assert.equal(await drawn(), "light");
  const more = `and ${colors.length - 5} more`;
  await page.locator(".messages > div").filter({ hasText: more }).waitFor();
  await page.locator(".top .settingsButton").click();
  const preview = page.locator(".appearancePreview");
  // A click on it must not reach a setting that has scrolled behind it.
  await preview.click();
  const shown = await preview.evaluate((el) =>
    [el, ...el.querySelectorAll("*")]
      .flatMap((e) =>
        [e, "::before", "::after"].map((p) => getComputedStyle(e, p === e ? null : p)),
      )
      .map((s) =>
        [
          s.color,
          s.background,
          s.borderTop,
          s.borderLeft,
          s.outline,
          s.boxShadow,
          s.textDecoration,
        ].join(),
      )
      .join(),
  );
  // The backdrop is behind the window that holds the preview.
  assert.deepEqual(
    colors.filter(({ rgb }) => !shown.includes(rgb)).map(({ name }) => name),
    ["scrim"],
  );
  // A small window shows all of it too.
  const cutOff = () =>
    preview
      .locator("pre")
      .evaluate((el) => [el.scrollWidth - el.clientWidth, el.scrollHeight - el.clientHeight]);
  await page.setViewportSize({ width: 360, height: 780 });
  assert.deepEqual(await cutOff(), [0, 0]);
  // It never covers the control that the keyboard is on, nor one typed in,
  // even where a larger interface leaves less room than it takes.
  const settings = page.getByRole("dialog", { name: "Settings", exact: true });
  const query = settings.getByRole("searchbox");
  const covered = () =>
    page.evaluate(() => {
      const control = document.activeElement;
      if (!control.closest(".setting")) return;
      const { top, bottom } = control.getBoundingClientRect();
      const list = control.closest(".settings").getBoundingClientRect();
      const sample = control
        .closest(".settings")
        .querySelector(".appearancePreview")
        .getBoundingClientRect();
      const visible = top >= Math.max(list.top, sample.bottom) - 1 && bottom <= list.bottom + 1;
      return visible ? "" : control.closest(".setting").textContent;
    });
  // Nothing is painted again while the colours stay the same.
  await page.evaluate(() => {
    window.repaints = 0;
    document.addEventListener("rvw-theme", () => window.repaints++);
  });
  for (const [scale, width, height] of [
    [75, 480, 900],
    [150, 720, 800],
    [125, 360, 780],
  ]) {
    await page.setViewportSize({ width, height });
    config("set", `viewer.interface_scale=${scale}`);
    await page.waitForFunction(
      (scale) =>
        getComputedStyle(document.documentElement).getPropertyValue("--interface-scale") === scale,
      String(scale / 100),
    );
    // Code keeps its size in a smaller interface.
    if (scale < 100) {
      assert.deepEqual(await cutOff(), [0, 0]);
      continue;
    }
    await query.fill("appearance");
    await settings.locator(".settingsSide select").selectOption("Appearance");
    let visits = 0;
    for (const key of ["Tab", "Shift+Tab"]) {
      for (let i = 0; i < 40; i++) {
        await page.keyboard.press(key);
        const setting = await covered();
        if (setting !== undefined) visits++;
        assert.ok(!setting, `${key} at ${scale}%, ${width} px: ${setting}`);
      }
    }
    assert.ok(visits > 50);
    const size = settings.getByLabel("Code size", { exact: true });
    await size.click();
    // Typing brings a field out from under the sample. End is not pressed
    // before it: on a Mac that scrolls the list, for as long as it takes.
    await size.evaluate((el) => {
      const list = el.closest(".settings");
      list.scrollTop += el.getBoundingClientRect().top - list.getBoundingClientRect().top;
    });
    assert.ok(await covered(), `The sample at ${scale}%, ${width} px`);
    await size.press("0");
    assert.equal(await covered(), "", `Typing at ${scale}%, ${width} px`);
    await size.press("Backspace");
  }
  assert.equal(await page.evaluate(() => window.repaints), 0);
  config("unset", "viewer.interface_scale");
  await query.fill("");
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.keyboard.press("Escape");
  // The outline of what the keyboard is on has a colour of its own.
  const ring = colors.find(({ name }) => name === "focus").rgb;
  const outlined = (selector) =>
    page.waitForFunction(
      ([selector, ring]) => {
        // A list draws its rows again a moment after the window's size changes.
        const el = document.querySelector(selector);
        return el && getComputedStyle(el).outlineColor === ring;
      },
      [selector, ring],
    );
  await page.locator(".tree").focus();
  await outlined(".tree .cursor");
  await page.locator(".code").focus();
  await page.keyboard.press("c");
  await page.locator(".blurb textarea:focus").waitFor();
  await outlined(".blurb textarea");
  await page.keyboard.press("Escape");
  config("set", "viewer.color_scheme=Nord");
  await settled("Nord", true);
  const comparison = {
    "viewer.added_line_tint": "Off",
    "viewer.added_highlight": "Faint",
    "viewer.added_keep_syntax": true,
    "viewer.deleted_line_tint": "Faint",
    "viewer.deleted_highlight": "Off",
    "viewer.show.added_sign": false,
  };
  // The word, its line and its sign, on each side.
  const changedLines = async () => {
    for (const side of ["head", "base"])
      await page.locator(`.code .${side} .word`).first().waitFor();
    return page.evaluate(() =>
      ["head", "base"].flatMap((side) => {
        const word = document.querySelector(`.code .${side} .word`);
        const cell = word.closest(".cell");
        return [word, cell, cell.querySelector(".sign")].map((el) => {
          const { color, backgroundColor } = getComputedStyle(el);
          return `${color} on ${backgroundColor}`;
        });
      }),
    );
  };
  const plain = await changedLines();
  config(
    "set",
    "--changes",
    JSON.stringify(Object.entries(comparison).map(([key, value]) => ({ key, value }))),
  );
  await page.waitForFunction(() => document.documentElement.dataset.hide === "added_sign");
  const painted = await changedLines();
  assert.deepEqual(
    painted.map((style, i) => style !== plain[i]),
    [true, true, true, true, true, false],
  );
  // A window starts in its last colours, before any setting has arrived. What
  // the page cannot have stored is dropped: another property, or no colour.
  const inline = () =>
    page.evaluate(() =>
      ["paper", "bar-height"].map((name) =>
        document.adoptedStyleSheets[0].cssRules[0].cssRules[0].style.getPropertyValue(`--${name}`),
      ),
    );
  await page.evaluate(() => {
    const look = JSON.parse(localStorage.getItem("rvw.look"));
    Object.assign(look.colors, { paper: "url(/probe.png)", "bar-height": "#ffffffff" });
    localStorage.setItem("rvw.look", JSON.stringify(look));
  });
  const release = Promise.withResolvers();
  await page.route("**/owner/find_settings", async (route) => {
    if (route.request().postDataJSON().query === "appearance") await release.promise;
    await route.continue();
  });
  try {
    await page.reload({ waitUntil: "commit" });
    await page.locator("#root > *").first().waitFor();
    await settled(
      "Nord",
      true,
      colors.filter(({ name }) => name !== "paper"),
    );
    assert.deepEqual(await inline(), ["", ""]);
    assert.deepEqual(await changedLines(), painted);
  } finally {
    release.resolve();
    await page.unrouteAll({ behavior: "wait" });
  }
  await settled("Nord", true);
  // A change without a value puts the default back.
  const keys = ["viewer.color_scheme", ...Object.keys(comparison), ...colors.map((c) => c.key)];
  config("set", "--changes", JSON.stringify(keys.map((key) => ({ key }))));
  await settled("One Dark", false);
  assert.equal(await background(), original);
  assert.equal(await drawn(), "dark");
  // With a scheme for light, each has colours of its own and the system picks one.
  const wears = (...look) =>
    page.waitForFunction((look) => {
      const { theme } = document.documentElement.dataset;
      const painted = getComputedStyle(document.documentElement);
      const [paper, comment] = ["--paper", "--comment"].map((n) => painted.getPropertyValue(n));
      return JSON.stringify([theme, paper, comment, painted.colorScheme]) === JSON.stringify(look);
    }, look);
  const byLight = ["GitHub Light", "#fff", "#204060ff", "light"];
  const byDark = ["Nord", "#102030ff", "#97a6be", "dark"];
  await page.emulateMedia({ colorScheme: "light" });
  config("set", "viewer.color_scheme=Nord", "viewer.colors.background=#102030");
  await wears(...byDark);
  config("set", "viewer.light_scheme=GitHub Light", "viewer.light_colors.comment=#204060");
  await wears(...byLight);
  await page.emulateMedia({ colorScheme: "dark" });
  await wears(...byDark);
  // Both are there before any setting has arrived.
  await page.route("**/owner/find_settings", (route) => route.abort());
  await page.emulateMedia({ colorScheme: "light" });
  await page.reload({ waitUntil: "commit" });
  await wears(...byLight);
  await page.emulateMedia({ colorScheme: "dark" });
  await wears(...byDark);
  await page.unroute("**/owner/find_settings");
  await page.reload();
  const lightKeys = ["color_scheme", "colors.background", "light_scheme", "light_colors.comment"];
  const unset = lightKeys.map((key) => ({ key: `viewer.${key}` }));
  config("set", "--changes", JSON.stringify(unset));
  await settled("One Dark", false);
  await page.emulateMedia({ colorScheme: null });
  // On a see-through page, equal colours have equal pickers, whichever was
  // painted before them.
  config(
    "set",
    "viewer.colors.background=rgb(30 40 50 / 50%)",
    "viewer.colors.success=#f0f8",
    "viewer.colors.accent=red",
  );
  await page.waitForFunction(
    () => getComputedStyle(document.documentElement).getPropertyValue("--green") === "#ff00ff88",
  );
  await page.locator(".top .settingsButton").click();
  const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
  const search = dialog.getByRole("searchbox");
  const pickers = () =>
    Promise.all(
      ["Added lines", "Added word highlight color", "Added underline"].map((name) =>
        dialog.getByLabel(`Pick ${name}`, { exact: true }).inputValue(),
      ),
    );
  await search.fill("comparisons");
  const [first, ...others] = await pickers();
  assert.deepEqual(others, [first, first]);
  // The colours of the light scheme are listed once there is one.
  await search.fill("color for added");
  const lightLine = dialog.getByLabel("Added lines (light)", { exact: true });
  await dialog.getByLabel("Added lines", { exact: true }).waitFor();
  assert.equal(await lightLine.count(), 0);
  config("set", "viewer.light_scheme=GitHub Light");
  await lightLine.waitFor();
  config("unset", "viewer.light_scheme");
  await lightLine.waitFor({ state: "detached" });
  // Each scheme counts and resets only the colours on top of it.
  await search.fill("color scheme");
  const three = dialog.getByText("3 colors of your own are on top.");
  await three.waitFor();
  config("set", "viewer.light_scheme=GitHub Light", "viewer.light_colors.comment=red");
  const one = dialog.getByText("1 color of your own is on top.");
  await one.waitFor();
  await dialog.getByRole("button", { name: "Follow scheme for all light colors" }).click();
  await one.waitFor({ state: "detached" });
  await three.waitFor();
  // One that is set counts as changed without a light scheme too, and stays when
  // it is reset there. The others do not come with it.
  config("unset", "viewer.light_scheme");
  config("set", "viewer.light_colors.string=red");
  await search.fill("");
  const changedOnes = dialog.getByRole("radio", { name: /^Modified/ });
  await changedOnes.check();
  const lightString = dialog.getByRole("group", { name: "Strings (light)", exact: true });
  await lightString.getByText("Modified").waitFor();
  const amount = async () =>
    Number((await changedOnes.locator("xpath=..").textContent()).match(/\d+/)[0]);
  const modifiedOnes = await amount();
  assert.equal(await dialog.locator(".setting .modified").count(), modifiedOnes);
  await lightString.getByRole("button", { name: /^Follow scheme/ }).click();
  await lightString.getByText("Modified").waitFor({ state: "detached" });
  assert.equal(await lightString.count(), 1);
  assert.equal(await amount(), modifiedOnes - 1);
  await search.fill("viewer.colors.current_line");
  await search.fill("comparisons");
  assert.deepEqual(await pickers(), [first, first, first]);
  await dialog.getByRole("button", { name: "Reset colors", exact: true }).click();
  await settled("One Dark", false);
  await search.fill("");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
}

async function appearance(page, dialog) {
  const font = dialog.getByRole("combobox", { name: "Code font", exact: true });
  const scheme = dialog.getByRole("combobox", { name: "Color scheme", exact: true });
  const ligatures = dialog.getByLabel("Ligatures and arrows", { exact: true });
  const reset = dialog.getByRole("button", { name: "Reset appearance" });
  const applied = (family, paper, joins) =>
    page.waitForFunction(
      ([family, paper, joins]) => {
        const code = document.querySelector(".code code.source");
        if (!code) return false;
        const style = getComputedStyle(code);
        return (
          style.fontFamily.startsWith(`"${family}"`) &&
          [...document.fonts].some(
            (f) => f.family.replaceAll('"', "") === family && f.status === "loaded",
          ) &&
          getComputedStyle(document.querySelector(".canvas")).backgroundColor === paper &&
          (joins
            ? style.fontFeatureSettings.includes("ss01") &&
              style.fontFeatureSettings.includes("ss02")
            : style.fontVariantLigatures === "none")
        );
      },
      [family, paper, joins],
    );
  const defaults = () => applied("Commit Mono", "rgb(40, 44, 52)", true);
  const custom = () => applied("JetBrains Mono", "rgb(255, 255, 255)", false);
  const gear = page.locator(".top .settingsButton");
  await gear.click();
  await defaults();
  assert.equal(await font.inputValue(), "Commit Mono");
  assert.ok(await ligatures.isChecked());
  assert.equal(await scheme.inputValue(), "One Dark");
  assert.deepEqual(await font.locator("option").allTextContents(), [
    "Commit Mono",
    "JetBrains Mono",
    "Fira Code",
    "Source Code Pro",
    "IBM Plex Mono",
    "System monospace",
    "Another font",
  ]);
  assert.deepEqual(await scheme.locator("option").allTextContents(), [
    "One Dark",
    "GitHub Dark",
    "Dracula",
    "Nord",
    "GitHub Light",
    "Solarized Light",
  ]);
  // Verify the bundled glyphs actually change, with all source columns intact.
  const operators = dialog.locator(".appearancePreview .t-operator");
  assert.deepEqual(await operators.allTextContents(), ["=>", "==="]);
  const glyphs = () => Promise.all([0, 1].map((i) => operators.nth(i).screenshot()));
  const widths = () =>
    operators.evaluateAll((nodes) => nodes.map((el) => el.getBoundingClientRect().width));
  const joined = await glyphs();
  const columns = await widths();
  await ligatures.uncheck();
  await applied("Commit Mono", "rgb(40, 44, 52)", false);
  const separate = await glyphs();
  for (const i of [0, 1]) assert.ok(!joined[i].equals(separate[i]), "operator did not change");
  assert.deepEqual(await widths(), columns);
  // Any other font is typed.
  await font.selectOption({ label: "Another font" });
  const typed = dialog.getByLabel("Code font name", { exact: true });
  await typed.fill("Another Mono");
  await typed.press("Enter");
  await page.waitForFunction(() =>
    getComputedStyle(document.querySelector(".code")).fontFamily.startsWith('"Another Mono", '),
  );
  await font.selectOption({ label: "Commit Mono" });
  await typed.waitFor({ state: "detached" });
  const release = Promise.withResolvers();
  await page.route(
    "**/owner/change_settings",
    async (route) => {
      await release.promise;
      await route.continue();
    },
    { times: 1 },
  );
  try {
    await font.selectOption({ label: "JetBrains Mono" });
    await scheme.selectOption({ label: "GitHub Light" });
    await page.keyboard.press("Escape");
    await gear.click();
    assert.equal(await font.inputValue(), "JetBrains Mono");
    assert.equal(await scheme.inputValue(), "GitHub Light");
  } finally {
    release.resolve();
  }
  await custom();
  await dialog.getByRole("searchbox").fill("comparisons");
  assert.equal(await dialog.getByLabel("Pick Added lines").inputValue(), "#116329");
  assert.equal(await dialog.getByLabel("Pick Deleted lines").inputValue(), "#c6212c");
  await dialog.getByRole("searchbox").fill("");
  await reset.click();
  await defaults();
  await page.keyboard.press("Escape");
  const notice = page.locator(".messages > div").filter({ hasText: "Color scheme → One Dark" });
  await notice.getByRole("button", { name: "Undo" }).click();
  await custom();
  await gear.click();
  await reset.click();
  await defaults();
  await page.keyboard.press("Escape");
  // It leaves the marks in the scroll bar in reach, in a narrow tab too.
  const clear = async () => {
    const [strip, box] = [await page.locator(".marks").boundingBox(), await notice.boundingBox()];
    assert.ok(box.x >= 0 && box.x + box.width <= strip.x, JSON.stringify([strip, box]));
  };
  await clear();
  const size = page.viewportSize();
  if (size) {
    await page.setViewportSize({ ...size, width: 360 });
    await page.waitForFunction(() => innerWidth === 360);
    await clear();
    await page.setViewportSize(size);
  }
  await notice.getByRole("button", { name: "Dismiss" }).click();
}

// The unwrapped file fits on screen. Resetting its height index while
// changing fonts would clamp the scroll position before measuring the wraps.
// Generated JSON of 3 MB, written again in another order. A comparison that is quadratic
// there, or one for each range, would take longer than Git operations may.
async function generatedFiles(page, { dir, git, agent, run, rvw }) {
  mkdirSync(dir);
  const put = (name, text) => writeFileSync(join(dir, name), text);
  const entry = (i) => `  {\n    "id": ${i},\n    "name": "item ${i}",\n    "tags": []\n  },\n`;
  const entries = (swap) => Array.from({ length: 50000 }, (_, i) => entry(i ^ swap)).join("");
  put("api.json", `[\n${entries(0)}]\n`);
  put("line.js", "a");
  git("-C", dir, "init", "-q", "-b", "main");
  git("-C", dir, "add", ".");
  git("-C", dir, "commit", "-qm", "Before");
  put("api.json", `[\n${entries(1)}]\n`);
  put("line.js", "a".repeat(2_200_000));
  put("new.json", " \n".repeat(600_000));
  const lines = (i) => [[3000 * i + 3, 3000 * i + 4]];
  const review = agent("submit", {
    repo: dir,
    head: "WORKTREE",
    base: "HEAD",
    mode: "non_blocking",
    items: Array.from({ length: 60 }, (_, i) => ({ path: "api.json", lines: lines(i) })),
  });
  await page.goto(review.url);
  const row = (text) => page.locator(".code .row").filter({ hasText: text });
  await row('"id": 1,').first().waitFor();
  await page.locator(".banner").filter({ hasText: "Plain text · too long to colour" }).waitFor();
  // With large text the lines are taller than what a browser draws, and the page says
  // that the end is missing. It is back with the text as it was, in the open file.
  const cut = page.locator(".banner").filter({ hasText: "The end of this file does not show" });
  const looks = ["viewer.code_scale", "viewer.line_spacing"];
  run(rvw, ["config", "set", `${looks[0]}=300`]);
  run(rvw, ["config", "set", `${looks[1]}=200`]);
  await cut.waitFor();
  for (const key of looks) run(rvw, ["config", "unset", key]);
  await cut.waitFor({ state: "detached" });
  await page.keyboard.press("End");
  await row('"id": 49998,').first().waitFor();
  const anchor = JSON.stringify({ path: "api.json", lines: [250_001, 250_001] });
  const at = ["--review", review.review_id, "--revision", "1", "--anchor", anchor];
  run(rvw, ["thread", "start", ...at, "--body", "Why?", "--session", "helper"]);
  const { threads } = JSON.parse(run(rvw, ["status", review.review_id]));
  assert.equal(threads[0].original.quote, "  },");
  // What does not show says why, and offers the editor.
  await page.route("**/owner/open_editor", (route) => route.fulfill({ body: "" }));
  await routesApply(page);
  for (const [path, reason] of [
    ["new.json", "1.2 MB, over the 1 MB for a file that Git does not track. "],
    ["line.js", "Changed, but too large to compare. One line of 2.1 MB, over the 2 MB "],
  ]) {
    await page.locator(`.file[data-path="${path}"]`).click();
    const empty = page.locator(".empty").filter({ hasText: reason });
    const edited = page.waitForRequest("**/owner/open_editor");
    await empty.getByRole("button", { name: "Open in editor" }).click();
    assert.equal((await edited).postDataJSON().path, path);
  }
  await page.unroute("**/owner/open_editor");
}

async function wrappedAppearance(page, { repo, put, agent }) {
  const path = "wrapped.js";
  put(path, `const n = 1;\n${`// ${"word ".repeat(120)}\n`.repeat(11)}`);
  const receipt = agent("submit", {
    repo,
    head: "WORKTREE",
    mode: "non_blocking",
    items: [{ path }],
  });
  await page.goto(receipt.url);
  const code = page.locator(`.code[aria-label="${path}"]`);
  await code.locator("#row-11").waitFor();
  const wasWrapped = await code.evaluate((el) => el.classList.contains("wrap"));
  if (!wasWrapped) await page.keyboard.press("y");
  await page.locator(".code.wrap #row-11").waitFor();
  const bottom = await code.evaluate((el) => {
    el.scrollTop = el.scrollHeight;
    return el.scrollTop;
  });
  assert.ok(bottom > 100);
  await page.locator(".top .settingsButton").click();
  const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
  const joins = dialog.getByLabel("Ligatures and arrows", { exact: true });
  await joins.uncheck();
  await page.waitForFunction(() => document.documentElement.dataset.ligatures === "off");
  assert.equal(await code.evaluate((el) => el.scrollTop), bottom);
  await dialog.getByLabel("Code font", { exact: true }).selectOption({ label: "Source Code Pro" });
  await page.waitForFunction(() => document.documentElement.dataset.font === "Source Code Pro");
  assert.ok(
    await code.evaluate((el) => Math.abs(el.scrollHeight - el.clientHeight - el.scrollTop) <= 1),
  );
  await dialog.getByRole("button", { name: "Reset appearance" }).click();
  await page.waitForFunction(() => document.documentElement.dataset.font === "Commit Mono");
  await page.keyboard.press("Escape");
  assert.equal(await code.evaluate((el) => el.scrollTop), bottom);

  // Changing the font features from the keyboard leaves the mouse over
  // the same name. Go must still follow that name without a pointer move.
  put(
    path,
    `function lookup() { return 42; }\n${"\n".repeat(11)}const answerForCurrentRequest = lookup();\n`,
  );
  const symbols = agent("submit", {
    repo,
    head: "WORKTREE",
    mode: "non_blocking",
    items: [{ path }],
  });
  await page.goto(symbols.url);
  await code.locator("#row-12 .source").waitFor();
  if (!(await code.evaluate((el) => el.classList.contains("wrap")))) await page.keyboard.press("y");
  await page.locator(".code.wrap #row-12").waitFor();
  await point(page, "answerForCurrentRequest = lookup", "lookup");
  await page.keyboard.press("Control+,");
  await dialog.waitFor();
  const settingsSearch = dialog.getByRole("searchbox", { name: "Search settings" });
  await settingsSearch.fill("After checking off");
  await dialog.getByText("Choose “Next with x” to go on").waitFor();
  await settingsSearch.fill("");
  await settingsSearch.pressSequentially("ligatures");
  const toggle = dialog.getByRole("checkbox", { name: "Ligatures and arrows" });
  await toggle.waitFor();
  for (let i = 0; i < 6 && !(await toggle.evaluate((el) => document.activeElement === el)); i++)
    await page.keyboard.press("Tab");
  assert.ok(await toggle.evaluate((el) => document.activeElement === el));
  await page.keyboard.press("Space");
  await page.waitForFunction(() => document.documentElement.dataset.ligatures === "off");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  await page.keyboard.press("g");
  await code.locator("#row-0.active").waitFor();
  await page.locator(".top .settingsButton").click();
  await dialog.getByRole("button", { name: "Reset appearance" }).click();
  await page.waitForFunction(() => document.documentElement.dataset.ligatures === "on");
  await page.keyboard.press("Escape");
  if (!wasWrapped) {
    await page.keyboard.press("y");
    await page.locator(".code:not(.wrap) #row-11").waitFor();
  }
}

// Exercise the same review commands in the browser and installed desktop.
export async function reviewSettings(page) {
  const gear = page.locator(".top").getByRole("button", { name: "Settings", exact: true });
  const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
  await gear.waitFor();
  assert.deepEqual(
    await page
      .locator(".reading .cap button")
      .evaluateAll((buttons) =>
        buttons.map((b) => b.ariaLabel ?? b.querySelector(".cut").textContent),
      ),
    ["Reading list", "Hide read items", "Add item"],
  );
  const check = async (name) => {
    const heading = dialog.getByRole("heading", { name: "Rubric and policy", exact: true });
    await heading.waitFor();
    if (name === "Rubric and policy") {
      // It stays in sight when the settings arrive above it and the rubric below.
      await dialog.locator(".setting").first().waitFor({ state: "attached" });
      await page.waitForFunction(() =>
        [...document.querySelectorAll(".reviewPolicy > div")].every((text) => text.offsetHeight),
      );
      await frames(page);
      const seen = await heading.evaluate((heading) => {
        const { left, top, bottom } = heading.getBoundingClientRect();
        const list = heading.closest(".settings").getBoundingClientRect();
        const front = document.elementFromPoint(left + 1, (top + bottom) / 2);
        return { above: list.top - top, below: bottom - list.bottom, front: front === heading };
      });
      assert.ok(seen.above <= 0 && seen.below <= 0 && seen.front, JSON.stringify(seen));
      assert.ok(await heading.evaluate((el) => el === document.activeElement));
    }
    await dialog.getByText("Revision 1 · Read-only", { exact: true }).waitFor();
    assert.equal(await dialog.locator(".reviewPolicy").locator("input,select,textarea").count(), 0);
    assert.match(await dialog.textContent(), /require_read/);
    if (!name) {
      // A search shows it only when it is meant.
      await dialog.getByRole("searchbox").fill("no such setting");
      await dialog.locator(".reviewPolicy").waitFor({ state: "detached" });
      await dialog.getByRole("searchbox").fill("policy");
      await dialog.locator(".reviewPolicy").waitFor();
    }
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "detached" });
  };
  await gear.click();
  await check();
  assert.ok(await gear.evaluate((button) => button === document.activeElement));
  await page.keyboard.press(process.platform === "darwin" ? "Meta+," : "Control+,");
  await check();
  for (const name of ["Settings", "Rubric and policy"]) {
    await page.keyboard.press("?");
    const search = page.getByRole("combobox", { name: "Find a command" });
    await search.fill(name);
    const result = page.locator("dialog .option").filter({ hasText: name });
    assert.equal(await result.count(), 1);
    if (name === "Settings")
      assert.match(await result.locator("kbd").textContent(), /^(Ctrl|⌘)-,$/);
    await search.press("Enter");
    await check(name);
  }
  await appearance(page, dialog);
  await motion(page);
}

export async function markdownEditor(page, root, env, repo, configure) {
  const launch = join(env.HOME, "launch");
  configure("set", `editor.command=${JSON.stringify([join(root, "open"), "{path}:{line}"])}`);
  try {
    await editorReady(page);
    async function check(line, key = true) {
      writeFileSync(launch, "");
      if (key) await page.keyboard.press("o");
      else await page.getByRole("button", { name: "Open in editor" }).click();
      const until = Date.now() + 3000;
      while (!readFileSync(launch, "utf8") && Date.now() < until)
        await new Promise((resolve) => setTimeout(resolve, 20));
      assert.equal(readFileSync(launch, "utf8"), `${join(repo, "guide.md")}:${line}`);
    }

    const doc = page.locator(".document");
    await doc.focus();
    for (const selector of ["article > ul > li", "li ul li", "tr.md-row", "pre"]) {
      const rows = doc.locator(selector);
      await rows.first().evaluate((row) => row.scrollIntoView());
      await doc.evaluate(() => new Promise(requestAnimationFrame));
      await doc.evaluate((el) => {
        window.scrolled = false;
        el.addEventListener(
          "scrollend",
          () => {
            window.scrolled = true;
          },
          { once: true },
        );
      });
      await page.keyboard.press("PageDown");
      await page.waitForFunction(() => window.scrolled);
      const expected = await rows.evaluateAll((rows) => {
        const { top, bottom } = document.querySelector(".document").getBoundingClientRect();
        const row = rows.find((r) => r.getBoundingClientRect().top >= top);
        if (row && row.getBoundingClientRect().top < bottom) return Number(row.textContent);
        if (rows[0].matches("pre") && rows[0].getBoundingClientRect().bottom > bottom)
          return Number(rows[0].dataset.lines.split("-")[0]);
      });
      assert.ok(expected, selector);
      await check(expected);
    }
    for (const key of [true, false]) {
      await doc.locator("h2").hover();
      await check(2001, key);
    }
  } finally {
    configure("unset", "editor.command");
  }
}

// The bars name no revision until something else than the newest is on screen. Then
// they say what it is, with the way back, and nothing beside that moves.
async function barsWithoutRevisions(page) {
  const press = (key) => page.keyboard.press(key);
  const button = (name) => page.getByRole("button", { name, exact: true });
  const bars = () => page.locator(".top, .toolbar, footer").allTextContents();
  const places = () =>
    page
      .locator(".top > button, .toolbar h1, .fileBar")
      .evaluateAll((all) =>
        all.map((el) => [el.getBoundingClientRect().x, el.getBoundingClientRect().y]),
      );
  assert.doesNotMatch((await bars()).join(" "), /revision/i);
  await button("Compare with").click();
  await page.locator(".picker .choices button").first().waitFor();
  assert.equal(
    await page
      .locator(".picker")
      .getByText(/Revision \d/)
      .count(),
    0,
  );
  await press("Escape");
  const before = await places();
  await since(page, 1);
  const back = button("What changed since revision 1 · Back to the whole review");
  await back.waitFor();
  assert.deepEqual(await places(), before);
  await page.locator("footer").getByText("Revision 2").waitFor();
  const command = async (name) => {
    await press("Control+Shift+p");
    await page.getByLabel("Find a command").fill(name);
    await press("Enter");
  };
  await command("Back to the whole review");
  await back.waitFor({ state: "detached" });
  // Comments opens under its button, which has the focus again afterwards.
  const feedback = page.locator(".top .feedbackButton");
  await feedback.click();
  const [from, menu] = await Promise.all(
    [feedback, page.locator(".feedbackMenu")].map((el) => el.boundingBox()),
  );
  assert.ok(menu.y >= from.y + from.height && menu.y < from.y + from.height + 20);
  assert.ok(Math.abs(menu.x + menu.width - from.x - from.width) < 2);
  await press("Escape");
  assert.ok(await feedback.evaluate((el) => el === document.activeElement));
  await command("What changed since revision 1");
  await back.waitFor();
}

// A real paired Chromium page, the packaged binary and an isolated repository.
// The desktop test owns the disposable home and tears down the daemon.
export async function exerciseClient(page, rvw, root, env, phase) {
  const repo = join(root, "fruit");
  mkdirSync(join(repo, "src"), { recursive: true });
  mkdirSync(join(repo, ".review-master"));
  const run = (binary, args, input) =>
    execFileSync(binary, args, {
      cwd: repo,
      env: { ...env, RVW_SESSION: "reader-test" },
      encoding: "utf8",
      input,
      timeout: 15000,
    }).trim();
  const git = (...args) =>
    run("git", [
      "-c",
      "user.name=Example",
      "-c",
      "user.email=example@example.invalid",
      "-c",
      "core.autocrlf=false",
      ...args,
    ]);
  const agent = (name, input) =>
    JSON.parse(run(rvw, [name, "--input", "-", "--json"], JSON.stringify(input)));
  const put = (name, value) => writeFileSync(join(repo, name), value);
  const commit = () => {
    git("add", ".");
    git("commit", "-qm", "Inventory");
    return git("rev-parse", "HEAD");
  };
  git("init", "-q", "-b", "main");
  put(
    ".review-master/config.toml",
    'review.require_read=true\nreview.rubric={tour="Trace the **quantity**.",stock="Check the limit."}\n',
  );
  put("src/plan.rs", 'fn pick() { count("🍐", 100); }\n');
  const context = "no change\n".repeat(8);
  put("extra", `Before\n${context}check();\nstop();\n${context}Before\n`);
  put("keep", "Keep\n");
  put("emptied", "check();\n");
  const shared = Array.from({ length: 1199 }, (_, i) => `Original line ${i + 1}\n`).join("");
  const oldSide = shared + "Removed\n".repeat(123);
  const newSide =
    "Added first\n" + shared.replace("Original line 400\n", "New content on line 400\n");
  put("src/compare.txt", oldSide);
  put("retired", "No longer in the tree.\n");
  const base = commit();
  git("switch", "-qc", "change");
  unlinkSync(join(repo, "retired"));
  put("emptied", "");
  put("src/plan.rs", 'fn pick() { count("🍐", 200); }\n');
  const extra = `After\n${context}${context}After\n`;
  put("extra", extra);
  put("src/compare.txt", newSide);
  put(".review-master/rubric.md", "Check quantities");
  const rows = Array.from({ length: 1200 }, (_, i) => `\tLine ${i + 1} · 🍐 日本語 e\u0301`);
  rows[1] = `a very long line ${rows[1].repeat(20)}`;
  const text = rows
    .map((row, i) => row + (i === rows.length - 1 ? "" : i % 2 ? "\r\n" : "\n"))
    .join("");
  put("src/rows.txt", text);
  // Each list item and table row displays its own source line.
  const guide = ["# Fruit\r", "\r"];
  for (const prefix of ["- ", "  - ", "| "]) {
    if (prefix === "  - ") guide.push("- Nested");
    if (prefix === "| ") guide.push("| Line |", "| --- |");
    for (let i = 0; i < 150; i++) guide.push(prefix + (guide.length + 1));
    guide.push("");
  }
  guide.push("```", ...Array(150).fill("Pears"), "```", "");
  while (guide.length < 2000) guide.push("**Pears** 🍐", "");
  guide[2000] = "## End";
  put("guide.md", guide.join("\n"));
  const head = commit();
  const items = [
    {
      path: "src/plan.rs",
      id: "pick",
      section: "Δ → fruit",
      note: "Check **quantity**.\n\n- Review counts.",
    },
    {
      path: "src/rows.txt",
      id: "rows",
      section: "Read second",
      lines: [
        [2, 302],
        [1190, 1191],
      ],
    },
    { path: "guide.md", id: "guide" },
  ];
  const submission = {
    repo,
    base,
    head,
    title: "The harvest",
    mode: "blocking",
    why: "Baskets went missing.",
    summary: `**Check** [link](https://example.invalid/) <img src=x>

| Fruit | Count |
| --- | ---: |
| Pear | 5 |
| Apple | 8 |
| Fig | 3 |

Count all three.`,
    items,
    options: [
      { id: "yes", label: "Request changes", detail: "Revise the inventory." },
      { id: "no", label: "Publish", detail: "Publish this inventory." },
    ],
  };
  const receipt = agent("submit", submission);
  const review_id = receipt.review_id;
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => {
    if (m.text().includes("Content Security Policy")) errors.push(m.text());
  });
  const find = (s) => page.locator(s);
  const button = (name) => page.getByRole("button", { name, exact: true });
  const press = (key) => page.keyboard.press(key);
  const active = async (row) => find(`.code[aria-activedescendant="row-${row}"]`).waitFor();
  const read = () => agent("status", { review_id }).review;
  const savedChecks = (count) => saved(() => read().items.read, count);
  // Read exactly the blob passed to the clipboard, without touching an OS
  // clipboard or normalizing CRLF on the host.
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", {
      value: {
        async write([item]) {
          window.copied = await (await item.getType("text/plain")).text();
        },
      },
    });
  });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(receipt.url);
  await find(".code:focus").waitFor();
  await reviewSettings(page);
  await diffAppearance(page);
  await motion(page);
  await generatedSettings(page);
  await outsideEdits(page, env, (...args) => run(rvw, ["config", ...args]));
  await schemeColors(page, (...args) => run(rvw, ["config", ...args]));
  await fileIcons(page, (...args) => run(rvw, ["config", ...args]));
  const settings = page.getByRole("dialog", { name: "Settings", exact: true });
  await button("Policy files changed").click();
  await settings.locator(".warning").filter({ hasText: ".review-master/rubric.md" }).waitFor();
  await settings.getByRole("heading", { name: "Repository rubric" }).waitFor();
  assert.ok((await settings.textContent()).includes(base));
  await find("dialog .markdown strong").filter({ hasText: "quantity" }).first().waitFor();
  const advice = find("dialog .markdown").filter({ hasText: "Check the limit." });
  await advice.waitFor();
  assert.equal(await advice.count(), 1);
  assert.equal(await find("dialog").getByText("tour", { exact: true }).count(), 1);
  await press("Escape");
  await find('.file.current[data-path="src/plan.rs"]').waitFor();
  for (const [path, icon] of [
    ["src", "folder-orange-code"],
    ["src/plan.rs", "rust"],
    ["extra", "document"],
  ]) {
    const glyph = find(
      `.file[data-path="${path}"] svg[aria-hidden=true] use[href="#file-icon-${icon}"]`,
    );
    // The reference can exist even when the packaged drawing is missing.
    await glyph.waitFor({ state: "visible" });
    assert.ok(await glyph.evaluate((el) => el.getBBox().width > 0));
  }
  assert.deepEqual(await find(".items h3").allTextContents(), ["Δ → fruit", "Read second"]);
  assert.deepEqual(await find(".itemLink .cut:first-child").allTextContents(), [
    "plan.rs",
    "rows.txt",
    "guide.md",
  ]);
  // The focus leaves the side panel, which would stay open with it in a narrow window.
  await find(".note li").first().click();
  // One button for the answers in every width, with a ground of its own.
  const respond = find(".top").getByRole("button", { name: "Respond", exact: true });
  const checkHeader = async () => {
    const summary = button("Summary");
    await summary.locator('svg[aria-hidden="true"]').waitFor();
    const background = (el) => el.evaluate((node) => getComputedStyle(node).backgroundColor);
    assert.notEqual(await background(summary), await background(respond));
    // A line over the height of the bar stands between them.
    const [info, line, control, bar] = await Promise.all(
      [summary, find(".top .answerDivider"), respond, find(".top")].map((el) => el.boundingBox()),
    );
    assert.ok(info.x + info.width <= line.x + 0.1 && line.x + line.width <= control.x + 0.1);
    assert.ok(line.width === 1 && Math.abs(line.height - info.height) < 1);
    assert.ok(Math.abs(control.height - info.height) < 1 && line.height <= bar.height);
  };
  // Every control fills its row and meets the next one. Labels and the free
  // space beside the path are the only places without a control.
  const checkBars = () =>
    page.evaluate(() => {
      const height = 3.1 * parseFloat(getComputedStyle(document.documentElement).fontSize);
      const problems = [];
      for (const bar of document.querySelectorAll(".top, .toolbar")) {
        const controls = [...bar.querySelectorAll("button, select")].filter(
          (el) => el.getClientRects().length,
        );
        if (controls.length < 4) problems.push("missing controls");
        const boxes = controls.map((el) => el.getBoundingClientRect());
        const { top } = bar.getBoundingClientRect();
        boxes.forEach((box, i) => {
          const name = controls[i].ariaLabel ?? controls[i].textContent;
          const row = (box.top - top) / height;
          if (Math.abs(box.height - height) > 1 || Math.abs(row - Math.round(row)) > 0.05)
            problems.push(`${name}: ${box.top - top}, ${box.height}`);
          const next = boxes[i + 1];
          // A label such as "vs" may stand between two controls.
          const joined =
            controls[i].nextElementSibling === controls[i + 1] &&
            !controls[i].nextSibling.data?.trim();
          if (next && joined && Math.abs(next.top - box.top) < 1 && next.left - box.right > 1)
            problems.push(`gap after ${name}`);
        });
      }
      const tools = [...document.querySelectorAll(".tools > button")];
      if (new Set(tools.map((el) => el.getBoundingClientRect().top)).size > 1)
        problems.push("an icon wraps alone");
      const path = document.querySelector(".path");
      const name = path.querySelector(".name");
      if (name.scrollWidth > name.clientWidth) problems.push("file name cut");
      const [box, slot] = [path, path.parentElement].map((el) => el.getBoundingClientRect());
      if (Math.abs(box.left + box.right - slot.left - slot.right) > 2)
        problems.push("path off centre");
      return problems;
    });
  // The colour under the pointer must visibly change, in place of whatever
  // fill or bar was there before.
  const checkHover = async () => {
    const same = [];
    const ground = (el) =>
      el.evaluate((node) => {
        for (let at = node; at; at = at.parentElement) {
          const colour = getComputedStyle(at).backgroundColor;
          const [r, g, b, alpha = 1] = colour.match(/[\d.]+/g).map(Number);
          if (alpha) return [r, g, b].map((n) => (colour.startsWith("color(") ? n * 255 : n));
        }
      });
    for (const control of await find(":is(.top, .toolbar) :is(button, select):enabled").all()) {
      if (!(await control.isVisible())) continue;
      await page.mouse.move(0, page.viewportSize().height - 1);
      const before = await ground(control);
      await control.hover();
      const after = await ground(control);
      if (Math.max(...before.map((n, i) => Math.abs(n - after[i]))) < 8)
        same.push(await control.evaluate((el) => el.ariaLabel ?? el.textContent));
    }
    assert.deepEqual(same, [], "every bar control shows the pointer");
  };
  await checkHeader();
  await checkHover();
  // With a single revision there is nothing to choose.
  assert.equal(await page.getByLabel("Revision", { exact: true }).count(), 0);
  assert.deepEqual(await checkBars(), []);
  for (const width of [1280, 1200, 1120, 1040]) {
    await page.setViewportSize({ width, height: 740 });
    assert.deepEqual(await checkBars(), [], `the bars at ${width} px`);
  }
  await page.setViewportSize({ width: 620, height: 740 });
  await checkHeader();
  await checkHover();
  assert.deepEqual(await checkBars(), []);
  await page.setViewportSize({ width: 1440, height: 900 });
  await button("Summary").click();
  assert.equal(await button("Summary").getAttribute("aria-expanded"), "true");
  await find(".summary strong")
    .getByText("Check", { exact: true })
    .or(find(".summary strong").filter({ hasText: "Check" }))
    .first()
    .waitFor();
  assert.equal(await find(".summary img").count(), 0);
  assert.equal(await find(".summary a").getAttribute("href"), "https://example.invalid/");
  // The reader learns why before what.
  const reason = await find(".summary").getByText("Baskets went missing.").boundingBox();
  assert.ok(reason.y < (await find(".summary strong").first().boundingBox()).y);
  assert.match(await find(".summary a").textContent(), /example.invalid/);
  const table = find(".summary table");
  const bounds = await table.locator("tr").evaluateAll((rows) =>
    rows.map((row) => {
      const { top, bottom } = row.getBoundingClientRect();
      return { top, bottom };
    }),
  );
  assert.equal(bounds.length, 4);
  for (const [i, row] of bounds.entries()) {
    assert.ok(row.bottom > row.top && (!i || row.top >= bounds[i - 1].bottom));
  }
  const after = await find(".summary").getByText("Count all three.").boundingBox();
  assert.ok(after.y >= bounds.at(-1).bottom);
  // A label, id or position cannot give one choice a different meaning or emphasis.
  const labels = submission.options.map((option) => option.label);
  const details = submission.options.map((option) => option.detail);
  async function checkOptions(container) {
    // Each description renders independently. The last one present can
    // still be the only one when the second Markdown reply is delayed.
    const options = find(`${container} .option`);
    const descriptions = options.locator(".markdown");
    await descriptions.nth(details.length - 1).waitFor();
    assert.deepEqual(await options.locator("bdi").allTextContents(), labels);
    assert.deepEqual(await descriptions.allTextContents(), details);
  }
  await checkOptions(".summary");
  const badge = find(".top .badge").filter({ hasText: "Blocking" });
  await button("Make non-blocking").click();
  await button("Make blocking").waitFor();
  assert.equal(await badge.count(), 0);
  assert.equal(read().mode, "non_blocking");
  await button("Make blocking").click();
  await badge.waitFor();
  assert.equal(read().mode, "blocking");
  await checkOptions(".summary");
  // The agent completes the action while the reader is still pressing it.
  // Releasing must not activate the opposite action that has just appeared.
  const amendments = [];
  const recordMode = (request) => {
    if (request.url().endsWith("/owner/amend_review")) amendments.push(request.postDataJSON().mode);
  };
  page.on("request", recordMode);
  for (const input of ["mouse", "Space"]) {
    for (const mode of ["non_blocking", "blocking"]) {
      const blocking = mode === "blocking";
      const action = button(blocking ? "Make blocking" : "Make non-blocking");
      if (input === "mouse") {
        await action.hover();
        await page.mouse.down();
      } else {
        await action.focus();
        await page.keyboard.down(input);
      }
      agent("amend", { review_id, revision: 1, mode });
      await button(blocking ? "Make non-blocking" : "Make blocking").waitFor();
      if (input === "mouse") await page.mouse.up();
      else await page.keyboard.up(input);
      assert.equal(await badge.count(), Number(blocking));
      assert.deepEqual(amendments, []);
      assert.equal(read().mode, mode);
    }
  }
  page.off("request", recordMode);
  await press("Escape");
  await respond.click();
  const choices = find("dialog .option");
  const emphasis = await choices.evaluateAll((buttons) =>
    buttons.map((button) => {
      const { backgroundColor, borderColor, color, fontWeight } = getComputedStyle(button);
      return { backgroundColor, borderColor, color, fontWeight };
    }),
  );
  assert.equal(emphasis.length, labels.length);
  assert.deepEqual(emphasis[0], emphasis[1]);
  assert.equal(await button(/Record response/).isDisabled(), true);
  await checkOptions("dialog");
  assert.deepEqual(await find("dialog .option kbd").allTextContents(), ["1", "2"]);
  await find("dialog .option").last().click();
  assert.equal(await button(/Record response/).isDisabled(), true);
  await press("Escape");
  await find(".row .head .word").filter({ hasText: "200" }).waitFor();
  await press("s");
  await find(".split .base .word").filter({ hasText: "100" }).waitFor();
  async function copied(value, key = "Control+c") {
    await page.evaluate(() => {
      window.copied = undefined;
    });
    await press(key);
    await page.waitForFunction((expected) => window.copied === expected, value);
  }
  await find(".split .base .word").filter({ hasText: "100" }).dblclick();
  await copied("100");
  // What was marked last is copied, here by the browser itself.
  await find(".toolbar h1").dblclick();
  await page.evaluate(() => {
    window.copied = undefined;
    const marked = () => {
      window.marked = String(getSelection());
    };
    window.addEventListener("copy", marked, { once: true });
  });
  await press(process.platform === "darwin" ? "Meta+c" : "Control+c");
  const marked = await page.waitForFunction(() => window.marked);
  assert.match(await marked.jsonValue(), /^\w+\s*$/);
  assert.equal(await page.evaluate(() => window.copied), undefined);
  // Lines that the keyboard marks after that count again.
  await find(".code").focus();
  await press("Control+a");
  await press("Control+c");
  await page.waitForFunction(() => window.copied);
  await find(".split .base .word").filter({ hasText: "100" }).dblclick();
  await copied("100");
  // A double click beside any text marks only such a gap, which does not show.
  const unseen = await find(".top .spacer").evaluate((gap) => {
    const range = document.createRange();
    range.selectNode(gap);
    getSelection().removeAllRanges();
    getSelection().addRange(range);
    return !getSelection().isCollapsed && !String(getSelection()).trim();
  });
  assert.ok(unseen);
  await copied("100");
  const plan = join(repo, "src/plan.rs");
  await find(".toolbar .path").click();
  await find(".messages .brief")
    .filter({ hasText: `Copied ${plan}` })
    .waitFor();
  assert.equal(await page.evaluate(() => window.copied), plan);
  // Moving away from the highlighted word must not change its side.
  await copied(`${plan}:1 @ ${base}`, "l");
  await press("y");
  await find(".code.wrap.split .head .word").dblclick();
  await copied("200");
  await press("Escape");
  await copied(`${plan}:1 @ ${head}`, "l");
  await press("y");
  await find(".code.split:not(.wrap) .word").first().waitFor();
  await press("s");
  await find(".code:focus:not(.split) .row").first().waitFor();
  phase("client check-offs and ranges");
  // Playwright can miss the route and response after a layout change. Hold
  // the viewer's next check at fetch until the CLI has replaced its target.
  const check = await page.evaluateHandle(() => {
    const original = window.fetch;
    const gate = Promise.withResolvers();
    const pending = { release: gate.resolve };
    window.fetch = async (url, init) => {
      if (url !== "/owner/check_item") return original(url, init);
      window.fetch = original;
      pending.body = JSON.parse(init.body);
      await gate.promise;
      const response = await original(url, init);
      pending.status = response.status;
      return response;
    };
    return pending;
  });
  const deadline = performance.now() + 15000;
  const remaining = () => ({ timeout: Math.max(1, deadline - performance.now()) });
  await press("x");
  const stale = await page.waitForFunction((pending) => pending.body, check, remaining());
  const { page: _, turn, ...sent } = await stale.jsonValue();
  assert.equal(typeof turn, "number");
  assert.deepEqual(sent, {
    review_id,
    revision: 1,
    item: "pick",
    target: { path: "src/plan.rs" },
    read: true,
  });
  agent("amend", {
    review_id,
    revision: 1,
    items: [{ ...items[0], path: "keep" }, ...items.slice(1)],
  });
  await check.evaluate((pending) => pending.release());
  const status = await page.waitForFunction((pending) => pending.status, check, remaining());
  assert.equal(await status.jsonValue(), 409);
  await check.dispose();
  await find('[data-item="pick"]').filter({ hasText: "keep" }).waitFor();
  assert.equal(await find(".item.current").count(), 0);
  assert.equal(await find(".items input:checked").count(), 0);
  agent("amend", { review_id, revision: 1, items });
  await find('[data-item="pick"].current').waitFor();
  await press("x");
  await find('[data-item="rows"].current').waitFor();
  await find(".progress").filter({ hasText: "1/3" }).waitFor();
  await button("Hide read items").click();
  assert.deepEqual(await find(".items h3").allTextContents(), ["Read second"]);
  await button("Show read items").click();
  await find('[data-item="pick"] input:checked').waitFor();
  await page.goto(receipt.items[1].url);
  await active(1);
  const code = find(".code");
  await press("Shift+k");
  await active(1);
  await press("Shift+j");
  await active(1189);
  await find(".banner").filter({ hasText: "Range 2 of 2 · head lines 1190–1191" }).waitFor();
  assert.equal(await code.locator(".currentRange").count(), 2);
  await press("Shift+j");
  await active(1189);
  await press("Shift+k");
  await active(1);
  await find("#row-3 .currentRange").waitFor();
  await find('[data-item="rows"].current').waitFor();
  const stripe = await code
    .locator("#row-1 .number:first-child")
    .evaluate((el) => getComputedStyle(el).boxShadow);
  assert.match(stripe, /4px 0px .*inset/);
  // The first 301-line range must extend past the old 24px cap. The second
  // range is offscreen. Clicking its bar must still jump to its first row.
  const marks = await find(".marks canvas:not(.findMarks)").evaluate((canvas) => {
    const { width, height } = canvas;
    const ctx = canvas.getContext("2d");
    const x = 7;
    const pixels = ctx.getImageData(x, 0, 1, height).data;
    const amber = (y) => {
      const [r, g, b] = pixels.subarray(y * 4, y * 4 + 3);
      return r > g && g > b;
    };
    const end = Math.ceil((302 * height) / 1200);
    let y = Math.floor(height / 1200);
    while (y < height && amber(y)) y++;
    const [r, g] = ctx.getImageData(width - 7, 1, 1, 1).data;
    return {
      width,
      changeOnRight: g > r,
      continuous: y === end,
      point: { x, y: Math.floor((1189 * height) / 1200) + 1 },
    };
  });
  assert.ok(marks.width >= 28);
  assert.ok(marks.continuous && marks.changeOnRight);
  await find(".marks").click({ position: marks.point });
  await active(1189);
  await code.focus();
  await press("Home");
  await active(0);
  // Keyboard focus stays on the source list and follows its active line.
  await code.locator(".active [data-side=head] .sign").waitFor();
  assert.deepEqual(
    await code.evaluate((el) => {
      const sign = el.querySelector(".active [data-side=head] .sign");
      return [
        el.matches(":focus-visible"),
        getComputedStyle(el).outlineStyle,
        getComputedStyle(sign).borderLeftStyle,
      ];
    }),
    [true, "none", "solid"],
  );
  await press("y");
  await find(".code.wrap #row-1").waitFor();
  assert.ok(
    await find("#row-1").evaluate((el) => el.offsetHeight > el.previousElementSibling.offsetHeight),
  );
  await code.focus();
  await press("Home");
  // Hit shaped glyphs in two distinct visual lines of one wrapped row.
  const offsets = [rows[1].indexOf("🍐"), rows[1].lastIndexOf("日本語")];
  const [from, to] = await find("#row-1 .ink").evaluate(
    (node, offsets) =>
      offsets.map((offset) => {
        const r = document.createRange();
        r.setStart(node.firstChild, offset);
        r.collapse(true);
        const box = r.getBoundingClientRect();
        return [box.left, box.top + box.height / 2];
      }),
    offsets,
  );
  assert.ok(to[1] > from[1]);
  await page.mouse.move(...from);
  await page.mouse.down();
  await page.mouse.move(...to);
  await page.mouse.up();
  await copied(rows[1].slice(...offsets));
  await press("Home");
  await press("Shift+End");
  await active(1199);
  assert.equal(await find("#row-0").count(), 0);
  assert.match(await code.ariaSnapshot(), /head line 1200, added.*Line 1200/);
  assert.equal(await find("#row-1199").getAttribute("aria-posinset"), "1200");
  assert.equal(await find("#row-1199").getAttribute("aria-setsize"), "1200");
  await copied(text);
  run(rvw, ["config", "set", "viewer.reference_format=with_text"]);
  try {
    await copied(`${join(repo, "src/rows.txt")}:1-1200 @ ${head}\n${text}`, "l");
  } finally {
    run(rvw, ["config", "unset", "viewer.reference_format"]);
  }
  await press("ArrowUp");
  await active(1198);
  const currentScroll = await code.evaluate((el) => el.scrollTop);
  agent("amend", { review_id, revision: 1, title: "Fresh harvest" });
  await find(".toolbar h1").filter({ hasText: "Fresh harvest" }).waitFor();
  assert.ok(currentScroll > 0);
  assert.equal(await code.evaluate((el) => el.scrollTop), currentScroll);
  await find(".code:focus").waitFor();
  await page.mouse.move(0, 0);
  await press("x");
  await find(".document h1").waitFor();
  assert.equal(await find(".document h2").textContent(), "End");
  await markdownEditor(page, root, env, repo, (...args) => run(rvw, ["config", ...args]));
  phase("client document loading");
  // Opening a long document cold only needs the first source page.
  const requests = [];
  const record = (req) => {
    const action = req.url().split("/").pop();
    if (action !== "file_rows" && action !== "markdown") return;
    const input = req.postDataJSON();
    if (input.path === "guide.md") requests.push([action, input.offset, input.side]);
  };
  page.on("request", record);
  await page.goto(receipt.items[2].url);
  await find(".document h1").waitFor();
  page.off("request", record);
  assert.deepEqual(requests, [
    ["file_rows", undefined, undefined],
    ["markdown", undefined, "head"],
  ]);

  await press("m");
  await find(".code .source").filter({ hasText: "Fruit" }).waitFor();
  // Hold the decoded result past cancellation, when aborting fetch is too late.
  await page.evaluate(() => {
    const read = Response.prototype.json;
    Response.prototype.json = async function () {
      const body = await read.call(this);
      if (this.url.endsWith("/owner/markdown") && body.events?.[0]?.tag === "h1") {
        Response.prototype.json = read;
        await new Promise((resolve) => {
          window.releaseGuide = resolve;
        });
      }
      return body;
    };
  });
  await press("m");
  await page.waitForFunction(() => !!window.releaseGuide);
  await find('[data-item="rows"] .itemLink').click();
  await active(1);
  await page.evaluate(() => window.releaseGuide());
  await page.evaluate(() => new Promise(requestAnimationFrame));
  assert.equal(await find(".document").count(), 0);
  await find('[data-item="guide"] .itemLink').click();
  await find(".document h1").waitFor();
  await press("m");
  await find(".code .source").filter({ hasText: "Fruit" }).waitFor();
  await press("x");
  await find(".progress").filter({ hasText: "3/3" }).waitFor();
  await savedChecks(3);
  await press("Shift+e");
  const include = page.getByLabel("Include", { exact: true });
  const lacks = page.getByLabel("Lacks", { exact: true });
  const contains = page.getByLabel("Contains", { exact: true });
  const changedFiles = find(".filters").getByLabel("Changed only");
  const clearFiles = find(".filters").getByRole("button", { name: "Clear" });
  const toggleDiff = async () => {
    // Toggling a comparison can reopen the guide as rendered Markdown.
    await find(".code:visible, .document:visible").focus();
    await press("d");
  };
  await include.press("l");
  assert.equal(await include.inputValue(), "l");
  await include.fill("^(extra|keep)$");
  await button("Include by regular expression").click();
  await contains.fill("E");
  await lacks.fill("aFtEr");
  await find(".filter b").filter({ hasText: "3" }).waitFor();
  await find('.file[data-path="keep"]').waitFor();
  assert.equal(await find('.file[data-path="extra"]').count(), 0);
  await contains.fill("");
  await lacks.fill("KeEp");
  await find(".filter b").filter({ hasText: "2" }).waitFor();
  await find('.file[data-path="extra"]').waitFor();
  assert.equal(await find('.file[data-path="keep"]').count(), 0);
  // Keep both filters active as the comparison adds or removes a base-only file.
  const countLabel = find(".files .hint");
  await countLabel.filter({ hasText: "1/10 files" }).waitFor();
  await toggleDiff();
  await countLabel.filter({ hasText: "1/9 files" }).waitFor();
  await toggleDiff();
  await countLabel.filter({ hasText: "1/10 files" }).waitFor();
  await clearFiles.click();
  assert.equal(await lacks.inputValue(), "");
  // An expression ends with it, whoever set it.
  await include.fill("*p");
  await find('.file[data-path="extra"]').waitFor({ state: "detached" });
  await find('.file[data-path="keep"]').waitFor();
  await clearFiles.click();
  await find(".filter b").waitFor({ state: "detached" });
  await changedFiles.check();
  await find(".filter b").filter({ hasText: "1" }).waitFor();
  await toggleDiff();
  await changedFiles.waitFor({ state: "detached" });
  await find(".filter b").waitFor({ state: "detached" });
  await find('.file[data-path="keep"]').waitFor();
  assert.ok(
    await clearFiles.evaluate((button) => {
      const row = button.parentElement.getBoundingClientRect();
      const box = button.getBoundingClientRect();
      return (
        getComputedStyle(button).borderStyle === "solid" && Math.abs(box.right - row.right) < 1
      );
    }),
  );
  await toggleDiff();
  await changedFiles.waitFor();
  assert.ok(await changedFiles.isChecked());
  await toggleDiff();
  await changedFiles.waitFor({ state: "detached" });
  await clearFiles.click();
  await toggleDiff();
  await changedFiles.waitFor();
  assert.equal(await changedFiles.isChecked(), false);
  await button("Include by regular expression").click();
  await include.fill("[");
  await find(".filters [role=alert]").waitFor();
  await include.fill("extra|keep");
  // The other field has file patterns still.
  await page.getByLabel("Exclude", { exact: true }).fill("*.nothing, k*p");
  await changedFiles.check();
  await find(".files .hint").filter({ hasText: "1/" }).waitFor();
  await find('.file[data-path="extra"]').click();
  await find(".head .source").filter({ hasText: "After" }).first().waitFor();
  await press("z");
  await showing(page, "Changes only").waitFor();
  await find(".code:focus .head .source").first().click();
  await press("Control+a");
  await copied(extra);
  await press("z");
  await showing(page, "Whole file").waitFor();
  assert.equal(await find(".item").count(), 3);
  await button("Clear").click();
  await find('.file[data-path="keep"]').waitFor();
  await button("Filter").click();
  await button("Add item").click();
  await page.getByLabel("Section", { exact: true }).fill("Mine");
  await find("dialog button[type=submit]").click();
  await find(".progress").filter({ hasText: "3/4" }).waitFor();
  // The key acts on the new item once the page is there.
  await find("dialog").waitFor({ state: "detached" });
  await find(".item.current").waitFor();
  await press("x");
  await find(".progress").filter({ hasText: "4/4" }).waitFor();
  await savedChecks(4);
  await press("r");
  await press("1");
  const note = find("dialog textarea");
  await note.fill("Ready to land.");
  await page.reload();
  await respond.waitFor();
  await code.focus();
  await press("r");
  await press("1");
  await press("Enter");
  const before = await code.evaluate((el) => el.scrollTop);
  agent("amend", { review_id, revision: 1, title: "Autumn harvest", mode: "non_blocking" });
  await find(".toolbar h1").filter({ hasText: "Autumn harvest" }).waitFor();
  assert.equal(await badge.count(), 0);
  assert.equal(await note.inputValue(), "Ready to land.");
  assert.equal(await note.evaluate((el) => el === document.activeElement), true);
  assert.equal(await code.evaluate((el) => el.scrollTop), before);
  assert.equal(
    await find("dialog")
      .getByText(/Agents can read your/)
      .count(),
    0,
  );
  const flag = find("dialog").getByRole("button", { name: "Flag this review" });
  await flag.click();
  await button(/Record response/).press("Enter");
  // The note is kept until the answer is recorded.
  await find("dialog").waitFor({ state: "detached" });
  assert.equal(await find(".top .hold .cut").textContent(), "Request changes");
  await code.focus();
  await press("r");
  await find("dialog")
    .getByText("Recording this response replaces your held answer to revision 1.")
    .waitFor();
  assert.equal(await note.inputValue(), "");
  await press("Escape");
  await button("Summary").click();
  assert.equal(await find(".summary .reviewMode").count(), 0);
  await press("Escape");
  await find(".top .hold button").click();
  await respond.waitFor();
  assert.equal(read().status, "pending");
  // Undo gives back what was written, to correct it.
  await press("r");
  assert.equal(await note.inputValue(), "Ready to land.");
  assert.equal(await find("dialog .option[aria-pressed=true]").count(), 1);
  assert.equal(await flag.getAttribute("aria-pressed"), "true");
  await press("Escape");
  agent("amend", { review_id, revision: 1, mode: "blocking" });
  await badge.waitFor();
  phase("client reconnect and settings");
  // Drop a live poll with a settings change in flight, verify the cursor
  // and the actor survive reconnection, and undo it from the notice.
  let interrupted, resumed;
  const unreached = find(".messages > div").filter({ hasText: "Failed to fetch" });
  const told = Promise.withResolvers();
  // Not limited with `times`. Once a page has no route left, Playwright lets go of
  // the requests it holds, and a route leaves the list as its last use starts.
  await page.route("**/owner/events", async (route) => {
    const body = route.request().postDataJSON();
    if (interrupted === undefined) {
      interrupted = body;
      run(rvw, ["config", "set", "review.undo_ms=0"]);
      await route.abort();
    } else {
      resumed ??= body;
      await told.promise;
      await route.continue();
    }
  });
  agent("amend", { review_id, revision: 1, summary: "Another pass" });
  await find(".messages").filter({ hasText: "Reconnecting" }).waitFor();
  // What failed meanwhile says so until the daemon answers again.
  await page.route("**/owner/check_item", (route) => route.abort(), { times: 1 });
  await find(".item input").first().click();
  await unreached.waitFor();
  // The daemon that answers again has another page.
  await page.route(new URL("/", page.url()).href, (route) =>
    route.fulfill({ body: '<script src="/assets/index-other.js"></script>' }),
  );
  told.resolve();
  await unreached.waitFor({ state: "detached" });
  const updated = find(".messages .bar").filter({ hasText: "was updated. Reload this page" });
  await updated.getByLabel("Dismiss").click();
  await page.unrouteAll({ behavior: "wait" });
  await find(".code").focus();
  const setting = find(".messages > div").filter({ hasText: /reader-test.*Undo window/ });
  await setting.waitFor();
  assert.equal(typeof interrupted.after, "number");
  // Who waits is asked again.
  assert.deepEqual({ ...resumed, listening: interrupted.listening }, interrupted);
  // The answer that Undo gave back is still chosen.
  await press("r");
  await find("dialog .option[aria-pressed=true]").waitFor();
  await note.fill("Ready.");
  // The launcher opens in front of a comment that is being written.
  const recorded = Promise.withResolvers();
  await page.route("**/owner/inbox/**", async (route) => {
    await recorded.promise;
    await route.continue();
  });
  await button(/Record response/).click();
  await find("dialog").waitFor({ state: "detached" });
  await code.focus();
  await press("c");
  const comment = find(".blurb textarea");
  await comment.fill("Half a thought");
  recorded.resolve();
  await find(".launcher").waitFor();
  await page.unrouteAll({ behavior: "wait" });
  assert.equal(await find(".top .response").textContent(), "Request changes");
  assert.equal(await find(".top .answerDivider").count(), 0);
  await press("Escape");
  await find(".launcher").waitFor({ state: "detached" });
  assert.equal(await comment.inputValue(), "Half a thought");
  await comment.fill("");
  await comment.press("Escape");
  assert.equal(read().response.note, "Ready.");
  assert.deepEqual(read().response.option, submission.options[0]);
  await button("Summary").click();
  const response = find(".summary h3").filter({ hasText: "Your response" });
  assert.equal(await response.textContent(), "Your response · Request changes");
  assert.equal(await find(".summary .reviewMode").count(), 0);
  await press("Escape");
  await setting.getByText("Undo", { exact: true }).click();
  await find(".messages > div")
    .filter({ hasText: /^You changed Undo window/ })
    .waitFor();
  await press("Shift+l");
  await find(".resolved").click();
  const reviewed = find(".entry").filter({ hasText: "Autumn harvest" });
  const historyAnswer = reviewed.locator("small").filter({ hasText: "responded" });
  assert.equal(await historyAnswer.textContent(), "responded Request changes");
  await reviewed.getByRole("button").first().click();
  // It opens at the newest revision, so it has to be there before the next one is sent.
  // The page behind the launcher shows the same answer.
  await find(".launcher").waitFor({ state: "detached" });
  await find(".top .response").waitFor();
  unlinkSync(join(repo, "extra"));
  const revision = commit();
  // Only revision two has a local override. Remove it before reading either record.
  run(rvw, ["config", "set", "--repo", ".", 'review.rubric={"local":"Check **storage**."}']);
  agent("revise", { review_id, head: revision, base: null, notes: "No extras" });
  run(rvw, ["config", "unset", "--repo", ".", "review.rubric"]);
  await news(page).click();
  const missing = find(".item").filter({ hasText: "Missing" });
  await missing.locator(".itemLink").click();
  await find(".empty").filter({ hasText: "Missing file or range" }).waitFor();
  assert.equal(await find(".row").count(), 0);
  for (const id of ["pick", "rows", "guide"]) {
    const checkbox = find(`[data-item="${id}"] input`);
    if (!(await checkbox.isChecked())) {
      await checkbox.click();
      await find(`[data-item="${id}"] input:checked`).waitFor();
    }
  }
  await find(".progress").filter({ hasText: "3/4" }).waitFor();
  await savedChecks(3);
  await respond.click();
  assert.equal(await button(/Record response/).isDisabled(), true);
  await press("Escape");
  assert.equal(
    await page.evaluate(async (review_id) => {
      const { owner } = await import("/session.js");
      return (await owner("respond", { review_id, revision: 2, option: "yes" })).status;
    }, review_id),
    409,
  );
  await press("x");
  await find(".progress").filter({ hasText: "4/4" }).waitFor();
  await savedChecks(4);
  await missing.locator("input").click();
  await find(".progress").filter({ hasText: "3/4" }).waitFor();
  await savedChecks(3);
  await find('[data-item="pick"] .itemLink').click();
  await button("Remove extra").click();
  await find(".progress").filter({ hasText: "/3" }).waitFor();
  await barsWithoutRevisions(page);
  await find('.file[data-path="extra"][data-status=Deleted]').waitFor();
  // Find a file has it too.
  await press("Control+p");
  await page.getByRole("combobox", { name: "Find a file" }).fill("extra");
  await find(".finder .option").filter({ hasText: "extraDeleted" }).click();
  // It went to that file, which is gone without the comparison.
  await find('.code[aria-label="extra"] .row.active').waitFor();
  await find('[data-item="pick"] .itemLink').click();
  await button("Compare with").click();
  await page.locator(".picker button.none").click();
  await find('.file[data-path="extra"]').waitFor({ state: "detached" });
  assert.equal(await find(".viewButton").count(), 0);
  await page.setViewportSize({ width: 560, height: 550 });
  await find("aside").waitFor({ state: "hidden" });
  await page.reload();
  await find(".code:focus").waitFor();
  await find("aside").waitFor({ state: "hidden" });
  await button("Settings").click();
  await settings.getByText("Revision 2 · Read-only").waitFor();
  await settings.getByRole("heading", { name: "Rubric at submission" }).waitFor();
  await settings.locator(".markdown strong").filter({ hasText: "storage" }).waitFor();
  await settings.getByRole("heading", { name: "Repository rubric" }).waitFor();
  await advice.waitFor();
  assert.doesNotMatch(await settings.textContent(), /Repository policy files changed/);
  await settings.getByRole("button", { name: /Close/ }).click();
  await page.setViewportSize({ width: 360, height: 480 });
  await change(page, "viewer.revisions_in_bar", true);
  const selectRevision = page.getByLabel("Revision", { exact: true });
  await selectRevision.waitFor();
  assert.deepEqual(await selectRevision.locator("option").allTextContents(), [
    "Revision 2",
    "Revision 1",
  ]);
  assert.match(await selectRevision.getAttribute("title"), /2 is the newest/);
  // The list is native, but reads as one more picker in the row.
  const look = (label) =>
    page.getByLabel(label, { exact: true }).evaluate((el) => {
      const style = getComputedStyle(el);
      const { height } = el.getBoundingClientRect();
      return [Math.round(height), style.fontSize, style.fontWeight, style.paddingLeft].concat([
        style.borderRadius,
        style.backgroundColor,
        style.color,
      ]);
    });
  assert.deepEqual(await look("Revision"), await look("At"));
  await checkHover();
  await selectRevision.selectOption("1");
  await button("Revision 1 of 2 · Back to the newest").waitFor();
  assert.ok(await find(".top").evaluate((el) => el.scrollWidth <= el.clientWidth));
  assert.equal(await button("Settings").getAttribute("aria-description"), "Policy files changed");
  await button("Settings").click();
  await settings.getByText("Revision 1 · Read-only").waitFor();
  await advice.waitFor();
  assert.doesNotMatch(await settings.textContent(), /storage/);
  assert.ok(await settings.locator(".contents").evaluate((el) => el.scrollWidth <= el.clientWidth));
  await press("Escape");
  await selectRevision.selectOption("2");
  await button("What changed since revision 1").waitFor();
  await page.setViewportSize({ width: 560, height: 550 });
  await button("Toggle left panel").click();
  await find("aside").waitFor();
  await press("Escape");
  await find("aside").waitFor({ state: "hidden" });
  await press("[");
  await find('[data-item="rows"] .itemLink').click();
  await find("aside").waitFor({ state: "hidden" });
  await page.setViewportSize({ width: 1440, height: 900 });
  await button("Launcher").click();
  await page.getByLabel("Blocking filter").selectOption("non_blocking");
  assert.equal(await find(".entry").count(), 0);
  // Without a matching review, Enter in the search opens the project, and so
  // does a double click on it. With nothing typed, Enter opens none, also when
  // a filter leaves no review.
  const search = page.getByRole("searchbox");
  const explored = [];
  const watch = (request) => request.url().endsWith("/owner/explore") && explored.push(request);
  page.on("request", watch);
  await button("Show only reviews of fruit").click();
  await search.press("Enter");
  await search.fill("fruit");
  await search.press("Enter");
  await find(".launcher").waitFor({ state: "detached" });
  assert.equal(explored.length, 1);
  page.off("request", watch);
  await button("Launcher").click();
  // A new folder that was typed here is the first one after it was left.
  mkdirSync(join(root, "orchard"));
  writeFileSync(join(root, "orchard", "trees.txt"), "Apple\n");
  await search.fill(join(root, "orchard"));
  await search.press("Enter");
  await find(".launcher").waitFor({ state: "detached" });
  await button("Launcher").click();
  await find(".repository").first().filter({ hasText: "orchard" }).waitFor();
  await button("Explore fruit").dblclick();
  await find(".launcher").waitFor({ state: "detached" });
  await button("Launcher").click();
  await page.getByLabel("Blocking filter").selectOption("blocking");
  await page.setViewportSize({ width: 800, height: 720 });
  const wide = await find(".entry .cut")
    .first()
    .evaluate((title) => {
      title.prepend("A long title ".repeat(20));
      const launcher = title.closest(".launcher");
      const wide = launcher.scrollWidth > launcher.clientWidth;
      title.firstChild.remove();
      return wide;
    });
  assert.ok(!wide, "a long title makes the start page wider than its window");
  // The search field keeps its room in a narrow window with large text.
  await page.setViewportSize({ width: 400, height: 720 });
  const room = await search.evaluate((el) => {
    const { style } = document.documentElement;
    style.setProperty("--interface-scale", "1.5");
    const { clientWidth } = el;
    style.removeProperty("--interface-scale");
    return clientWidth;
  });
  assert.ok(room > 100, `the search field takes ${room} px`);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.getByLabel("Sort reviews").selectOption("Title");
  await button("Show only reviews of fruit").click();
  await search.fill("not a review");
  assert.equal(await find(".entry").count(), 0);
  assert.equal(await find(".launcher").getByText("Nothing matches").count(), 2);
  // The keys on the way back stay when the focus leaves the search field.
  const way = button("Back to code");
  const keysBack = async () => [
    await way.locator("kbd").allTextContents(),
    await way.boundingBox(),
  ];
  const typing = await keysBack();
  assert.deepEqual(typing[0], ["Esc", "q"]);
  await page.getByLabel("Sort reviews").focus();
  assert.deepEqual(await keysBack(), typing);
  const [back, name] = await Promise.all(
    [button("Back to code"), find(".launcher header .brand")].map((el) => el.boundingBox()),
  );
  assert.ok(back.x + back.width <= name.x, "the way back comes first");
  await search.fill("autumn");
  await button("Close review Autumn harvest").click();
  await find(".resolved").filter({ hasText: "1" }).waitFor();
  phase("client revisions and queue");
  const empty = agent("submit", {
    repo,
    head: revision,
    mode: "non_blocking",
    title: "Plain snapshot",
  });
  await page.goto(empty.url);
  await find(".empty").filter({ hasText: "Empty file" }).waitFor();
  assert.equal(await find(".item,.badge,.viewButton").count(), 0);
  // The agent posts a new revision between the click and the server handling it.
  await button("Summary").click();
  await page.route(
    "**/owner/amend_review",
    async (route) => {
      agent("revise", { review_id: empty.review_id, head: revision, notes: "Another look" });
      await route.continue();
    },
    { times: 1 },
  );
  const modeReply = page.waitForResponse("**/owner/amend_review");
  await button("Make blocking").click();
  assert.equal((await modeReply).status(), 409);
  await news(page).waitFor();
  assert.equal(await find(".summary .reviewMode").count(), 0);
  assert.equal(agent("status", { review_id: empty.review_id }).review.mode, "non_blocking");
  const comparison = agent("submit", {
    repo,
    base,
    head,
    title: "Fast keyboard selections",
    mode: "non_blocking",
    items: [{ id: "jump", path: "src/compare.txt", base_lines: [[400, 400]] }],
  });
  run(rvw, ["config", "set", "--repo", ".", "viewer.default_layout=new"]);
  try {
    await page.goto(comparison.url);
    await diffViews(page);
  } finally {
    run(rvw, ["config", "unset", "--repo", ".", "viewer.default_layout"]);
  }
  // The middle deletion precedes its replacement. Jump from the deletion to
  // an unloaded addition or vice versa, then copy before the anchor arrives.
  for (const [split, keys, expected] of [
    [false, ["Home", "Shift+End"], newSide],
    [false, ["ArrowDown", "End", "Shift+Home"], oldSide],
    [false, ["Home", "ArrowDown", "Home", "Shift+ArrowDown", "Shift+End"], newSide],
    [false, ["Home", "Control+a"], newSide],
    [true, ["Home", "ArrowLeft", "ArrowDown", "Home", "Control+a"], oldSide],
    [true, ["Home", "ArrowRight", "ArrowDown", "Home", "Control+a"], newSide],
  ]) {
    // The viewer can prefetch distant rows as soon as the comparison opens.
    const pending = Promise.withResolvers();
    const match = "**/owner/file_rows";
    const pause = async (route) => {
      const { offset } = route.request().postDataJSON();
      if (offset === 0 || offset > 1000) await pending.promise;
      await route.continue();
    };
    await page.route(match, pause);
    try {
      await page.goto(comparison.url);
      await find(".code:focus .active .base.range").waitFor();
      if (split) {
        await press("s");
        await find(".code:focus.split .range").first().waitFor();
      }
      for (const key of keys) await press(key);
      assert.equal(await find("#row-0").count(), 0);
      await press("Control+c");
    } finally {
      pending.resolve();
      // Let paused handlers continue their requests before Playwright removes them.
      await page.unrouteAll({ behavior: "wait" });
    }
    await page.waitForFunction(() => typeof window.copied === "string");
    assert.equal(await page.evaluate(() => window.copied), expected, keys.join(" "));
  }
  await press("Shift+j");
  assert.equal(await find(".currentRange").count(), 0);
  agent("amend", {
    review_id: comparison.review_id,
    revision: 1,
    items: [
      {
        id: "jump",
        path: "src/compare.txt",
        lines: [[1200, 1200]],
        base_lines: [
          [400, 400],
          [900, 902],
        ],
      },
    ],
  });
  await page.goto(comparison.url);
  await find(".code:focus .active .base.range").waitFor();
  await press("s");
  await find(".code.split:focus").waitFor();
  await press("z");
  await showing(page, "Changes only").waitFor();
  await find(".code.split:focus .active .base.range").waitFor();
  await press("Shift+j");
  await showing(page, "Whole file").waitFor();
  await find('.split .active [data-side="base"].currentRange').waitFor();
  await find(".banner").filter({ hasText: "Range 3 of 3 · base lines 900–902" }).waitFor();
  // New only borrows Split for a base range. The last head line carries both
  // the current range and the count of lines removed after it.
  await press("s");
  await find(".code:not(.split):focus").waitFor();
  await press("u");
  await find(".code:not(.split):focus").waitFor();
  await press("Shift+k");
  await find(".split .active .base.currentRange").waitFor();
  await press("Shift+k");
  const count = find(".code:not(.split) .active .currentRange .removed.after");
  await count.waitFor();
  assert.equal(await count.textContent(), "−123");
  // Leave two pixels between the count and the five-pixel range inset.
  const gap = await count.evaluate(
    (el) => el.closest(".sign").getBoundingClientRect().right - el.getBoundingClientRect().right,
  );
  assert.ok(gap >= 7, `Removal count has only ${gap}px before the gutter edge`);
  await find(".banner").filter({ hasText: "Range 1 of 3 · head line 1200" }).waitFor();
  await press("Shift+j");
  await find(".split .active .base.currentRange").waitFor();
  await find(".banner").filter({ hasText: "Range 2 of 3 · base line 400" }).waitFor();
  await press("u");
  await find(".code:not(.split):focus").waitFor();
  await press("u");
  await showing(page, "Unified").waitFor();
  // A has already been opened so reopening it won't generate an opened
  // event to rescue a stale reply. Let the stream update B and the launcher
  // before the original get_review for A reaches the client.
  const entry = (title) => find(".entry button").filter({ hasText: title }).first();
  for (const change of ["amend", "revise"]) {
    await button("Launcher").click();
    await entry("Plain snapshot").click();
    await find(".toolbar h1").filter({ hasText: "Plain snapshot" }).waitFor();
    await button("Launcher").click();
    const match = "**/owner/get_review";
    const pause = async (route) => {
      const { review_id, revision: requested } = route.request().postDataJSON();
      if (review_id !== comparison.review_id || requested !== undefined) return route.continue();
      const response = await route.fetch();
      assert.ok(response.ok());
      if (change === "amend") {
        agent("amend", { review_id, revision: 1, title: "Amended selections", mode: "blocking" });
        await entry("Amended selections").waitFor();
      } else {
        agent("revise", { review_id, head: revision, notes: "Check again" });
        await entry("Amended selections").filter({ hasText: "Revision 2" }).waitFor();
      }
      await route.fulfill({ response });
    };
    await page.route(match, pause);
    await entry(change === "amend" ? "Fast keyboard selections" : "Amended selections").click();
    await find(".toolbar h1").filter({ hasText: "Amended selections" }).waitFor();
    await badge.waitFor();
    await page.unroute(match, pause);
  }
  const picker = page.getByLabel("Revision", { exact: true });
  await news(page).waitFor();
  assert.equal(await picker.inputValue(), "1");
  assert.equal(await picker.locator("option").count(), 2);
  // A file that is opened first keeps the revision, and the picker says so. Back
  // waits for the other revision and then leaves it, or its place if it fails.
  const shows = (revision, after) =>
    page
      .waitForFunction(
        (n) => document.querySelector('[aria-label="Revision"]')?.value === n,
        revision,
      )
      .catch((error) => {
        throw Error(`Revision ${revision} is not chosen after ${after}`, { cause: error });
      });
  // The page also reads the revision on screen again, when an event comes. Only
  // the one that is picked waits.
  const wanted = (request) =>
    request.url().endsWith("/owner/get_review") && request.postDataJSON().revision === 2;
  const pickSecond = async (fails) => {
    const release = Promise.withResolvers();
    await page.route("**/owner/get_review", async (route) => {
      if (!wanted(route.request())) return route.continue();
      await release.promise;
      if (fails) await route.fulfill({ status: 500, body: "{}" });
      else await route.continue();
    });
    const asked = page.waitForRequest(wanted);
    await picker.selectOption("2");
    await asked;
    await find(".code").focus();
    return release.resolve;
  };
  for (const [name, meanwhile, fails] of [
    ["opening a file", () => find(".tree").getByText("compare.txt").click(), false],
    ["Back", () => press("Alt+ArrowLeft"), false],
    ["a failure", () => press("d"), true],
  ]) {
    const release = await pickSecond(fails);
    await meanwhile();
    release();
    await shows("1", name);
    await page.unrouteAll({ behavior: "wait" });
  }
  // An answer is for the revision on screen, which stays.
  let release = await pickSecond();
  await press("r");
  await page.getByRole("dialog", { name: "Respond to revision 1" }).waitFor();
  await shows("1", "Respond");
  await find(".messages > div").filter({ hasText: "Stopped opening another page" }).waitFor();
  await press("Escape");
  release();
  await page.unrouteAll({ behavior: "wait" });
  // What is opened while a revision loads stays, and works on that one.
  release = await pickSecond();
  await press("Control+p");
  const finder = page.getByRole("combobox", { name: "Find a file" });
  await finder.fill("compare");
  release();
  await shows("2", "Find a file");
  assert.equal(await finder.inputValue(), "compare");
  await press("Enter");
  await finder.waitFor({ state: "detached" });
  await find('.code[aria-label="src/compare.txt"]').waitFor();
  await page.unrouteAll({ behavior: "wait" });
  await picker.selectOption("1");
  await page.waitForFunction(() => /Revision 1/.test(document.querySelector("footer").textContent));
  // Also when it opens before the browser has gone back.
  await find(".code").focus();
  await page.evaluate(() => {
    const gone = new Promise((done) => addEventListener("popstate", done, { once: true }));
    for (const init of [{ key: "ArrowLeft", altKey: true }, { key: "r" }])
      document.activeElement.dispatchEvent(
        new KeyboardEvent("keydown", { ...init, bubbles: true }),
      );
    return gone.then(() => {});
  });
  await page.waitForFunction(() => history.state.revision === 1);
  await page.getByRole("dialog", { name: "Respond to revision 1" }).waitFor();
  await press("Escape");
  await button("Summary").click();
  assert.equal(await find(".summary .reviewMode").count(), 0);
  await press("Escape");
  await press("r");
  await find("dialog .warning").filter({ hasText: "newer revision" }).waitFor();
  await press("Escape");
  // A policy warning and a blocking submission arrive while another
  // review is on screen. Neither one can take over the open review.
  git("switch", "-q", "main");
  put(
    ".review-master/config.toml",
    'review.require_read=true\nreview.blocking_paths=["src"]\nunknown.key=2\n',
  );
  commit();
  git("switch", "-q", "change");
  const required = agent("submit", {
    repo,
    head: revision,
    mode: "non_blocking",
    title: "Waiting for review",
  });
  await find(".messages").filter({ hasText: "Blocking review · Waiting for review" }).waitFor();
  await find(".messages").filter({ hasText: "Policy warning" }).waitFor();
  assert.equal(await find(".toolbar h1").textContent(), "Amended selections");
  await page.goto(required.url);
  await badge.waitFor();
  await button("Review warnings").click();
  await settings.getByRole("heading", { name: "Review warnings" }).waitFor();
  await settings.locator(".warning").filter({ hasText: "unknown.key" }).waitFor();
  await press("Escape");
  await button("Summary").click();
  await find(".reviewMode").filter({ hasText: "Policy requires a blocking review" }).waitFor();
  assert.equal(await button("Make non-blocking").count(), 0);
  phase("client large documents");
  // The source opens when the event limit prevents a page.
  // Keep the original guide so deleted rows cannot push Revised off the first page.
  put("guide.md", `# Revised\n\n${guide.join("\n")}\n\n${"# Example\n\n".repeat(11000)}`);
  const large = agent("submit", {
    repo,
    base: revision,
    head: "WORKTREE",
    mode: "non_blocking",
    items: [{ path: "guide.md" }],
  });
  requests.length = 0;
  page.on("request", record);
  await page.goto(large.url);
  await find(".banner").filter({ hasText: "Too many Markdown elements" }).waitFor();
  await find(".code .source").filter({ hasText: "Revised" }).waitFor();
  page.off("request", record);
  assert.equal(requests.filter(([action]) => action === "markdown").length, 1);
  await generatedFiles(page, { dir: join(root, "generated"), git, agent, run, rvw });
  await wrappedAppearance(page, { repo, put, agent });
  await motion(page);
  const config = (...args) => run(rvw, ["config", ...args]);
  phase("client removed lines");
  await removedLines(page, { dir: join(root, "removed"), git, agent, config, copied }, phase);
  phase("client scrolling");
  await latePage(page, { repo, put, agent });
  await stableWrap(page, { repo, base, head, agent });
  phase("client text sizes");
  const cli = (...args) => run(rvw, args);
  await textAndParts(page, { dir: join(root, "sizes"), git, agent, cli, copied }, phase);
  phase("client responses");
  // The reader asks the submitting agent to record the answer and finish.
  const delegated = agent("submit", {
    repo,
    head: revision,
    title: "Final inventory",
    options: [{ id: "ship", label: "Approve" }],
  });
  await page.goto(delegated.url);
  await respond.waitFor();
  agent("decide", {
    review_id: delegated.review_id,
    revision: 1,
    option: "ship",
    note: "Ready to ship.",
    close: true,
  });
  await find(".top .response")
    .filter({ hasText: /^Approve$/ })
    .waitFor();
  await button("Summary").click();
  await find(".summary").getByText("Recorded by agent session reader-test").waitFor();
  await find(".summary").getByText("Ready to ship.").waitFor();
  await press("Escape");
  await button("Launcher").click();
  await find(".resolved").click();
  const finished = find(".entry").filter({ hasText: "Final inventory" });
  await finished.locator("small").filter({ hasText: "closed Approve" }).waitFor();
  assert.equal(await finished.locator(".resolve").count(), 0);
  await entry("Final inventory").click();
  await find(".top .response")
    .filter({ hasText: /^Approve$/ })
    .waitFor();
  // Revisions submitted before settings existed have no saved rules.
  const legacy = agent("submit", {
    repo,
    head: revision,
    title: "Earlier review",
    options: [{ id: "left", label: "Keep left" }],
  });
  const reviewRoute = "**/owner/get_review";
  const beforeSettings = async (route) => {
    if (route.request().postDataJSON().review_id !== legacy.review_id) return route.continue();
    const response = await route.fetch();
    const view = await response.json();
    view.revision.rules = null;
    await route.fulfill({ response, json: view });
  };
  await page.route(reviewRoute, beforeSettings);
  try {
    await page.goto(legacy.url);
    await respond.waitFor();
    await button("Settings").click();
    await settings.getByText("No rules were saved with this revision.").waitFor();
    assert.doesNotMatch(await settings.textContent(), /require_read|Rules at submission/);
    await press("Escape");
    await respond.click();
    await find("dialog .option").filter({ hasText: "Keep left" }).click();
    await button("Flag this review").click();
    await button(/Record response/).click();
    await find(".top .hold .cut")
      .filter({ hasText: /^Keep left$/ })
      .waitFor();
    await find(".top .hold button").click();
    await respond.waitFor();
    assert.equal(agent("status", { review_id: legacy.review_id }).review.status, "pending");
  } finally {
    // The page can be reading the review again. Let that read be answered first.
    await page.unrouteAll({ behavior: "wait" });
  }
  const crowded = agent("submit", {
    repo,
    head: revision,
    title: "Cache TTL",
    mode: "blocking",
    options: ["Merge it", "Merge, follow up later", "Change it first"].map((label, i) => ({
      id: `choice${i}`,
      label,
    })),
    items: [{ path: "src/plan.rs" }],
  });
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto(crowded.items[0].url);
  await respond.waitFor();
  agent("revise", { review_id: crowded.review_id, head: revision, notes: "Second pass" });
  const revisionLink = news(page);
  await revisionLink.waitFor();
  assert.ok(await respond.isVisible(), "the notice leaves the button its room");
  await page.setViewportSize({ width: 1024, height: 650 });
  // A shrinking button used to paint its last letters over Settings.
  const end = await revisionLink.boundingBox();
  await page.mouse.click(end.x + end.width - 4, end.y + end.height / 2);
  await revisionLink.waitFor({ state: "hidden" });
  assert.equal(await picker.inputValue(), "2");
  assert.equal(await settings.count(), 0);
  await change(page, "viewer.revisions_in_bar");
  await page.setViewportSize({ width: 1440, height: 900 });
  await copyReferences(page, { repo, put, commit, agent });
  phase("lists and Find");
  await listsAndFind(page, { repo, put, commit, agent });
  phase("files panel");
  await filesPanel(page, repo, agent);
  phase("finding a symbol");
  await findsSymbols(page, repo, agent);
  if (process.env.RVW_MEASURE_CLIENT) {
    const { measure } = await import("./measure.mjs");
    await measure(page, { repo, git, put, agent, run });
  }
  phase("empty working tree side");
  const emptySide = agent("submit", {
    repo,
    base,
    head,
    title: "Empty side",
    mode: "non_blocking",
    items: [
      {
        path: "src/compare.txt",
        lines: [[1, 1]],
        base_lines: [
          [100, 102],
          [700, 702],
        ],
      },
    ],
  });
  put("src/compare.txt", "");
  await page.goto(emptySide.items[0].url);
  await find(".code .source").filter({ hasText: "Added first" }).waitFor();
  await button("At").click();
  await find(".picker .choices button").filter({ hasText: "Working tree" }).click();
  await find("#row-99 .base .source").filter({ hasText: "Original line 100" }).waitFor();
  await press("Shift+j");
  await find("#row-699.active .currentRange").waitFor();
  await press("Shift+k");
  await find("#row-99.active .currentRange").waitFor();
  await press("Shift+k");
  await find(".banner").filter({ hasText: "Range 1 of 2 · base lines 100–102" }).waitFor();
  assert.equal(await find(".currentRange").count(), 3);
  put("src/compare.txt", newSide);

  phase("deleted Markdown ranges");
  unlinkSync(join(repo, "guide.md"));
  const deleted = agent("submit", {
    repo,
    base: head,
    head: commit(),
    title: "Removed guide",
    mode: "non_blocking",
    items: [
      {
        path: "guide.md",
        base_lines: [
          [3, 5],
          [705, 707],
        ],
      },
    ],
  });
  await page.goto(deleted.items[0].url);
  await find(".code:focus .active .range").waitFor();
  await press("m");
  await find(".document h1").waitFor();
  await press("Shift+k");
  assert.ok(await find(".document h1").isVisible());
  await press("Shift+j");
  await find("#row-704.active .currentRange").waitFor();
  await find(".banner").filter({ hasText: "Range 2 of 2 · base lines 705–707" }).waitFor();
  // A rendered document is not in the Split that New only gives way to.
  await press("u");
  await find(".banner").filter({ hasText: "hidden" }).waitFor();
  await press("Shift+k");
  const borrowed = find(".banner").filter({ hasText: "Split for old lines" });
  await borrowed.waitFor();
  await press("m");
  await find(".document h1").waitFor();
  await borrowed.waitFor({ state: "detached" });

  phase("shortened reading list file");
  run(rvw, [
    "reading-list",
    "set",
    "--quiet",
    "--repo",
    repo,
    "--title",
    "Shortened",
    "--items",
    JSON.stringify([
      {
        id: "short",
        path: "src/rows.txt",
        lines: [
          [2, 3],
          [50, 52],
          [900, 903],
        ],
      },
    ]),
  ]);
  // The first two moved with their code, and the last one is gone.
  const kept = text.split("\n").slice(0, 80).join("\n");
  put("src/rows.txt", `More\nlines\nabove\n${kept}`);
  const exploration = await page.evaluate(async (repo) => {
    const { owner } = await import("/session.js");
    return (await (await owner("explore", { repo })).json()).exploration_id;
  }, repo);
  await page.goto(`${new URL(page.url()).origin}/#explore=${exploration}`);
  await find('[data-item="short"] .itemLink').click();
  await find(".code:focus .row").first().waitFor();
  await press("Shift+j");
  await active(52);
  await find("#row-54 .currentRange").waitFor();
  await find(".banner")
    .filter({ hasText: "Range 2 of 2 · head lines 53–55 · 1 range no longer in the file" })
    .waitFor();
  await press("Shift+j");
  await active(52);
  // While it is open the lines move again, and then go.
  run(rvw, ["config", "set", "viewer.refresh_ms=500"]);
  put("src/rows.txt", `And\nMore\nlines\nabove\n${kept}`);
  const reload = page.getByRole("button", { name: "Reload", exact: true });
  await reload.click();
  await find("#row-55 .currentRange").waitFor();
  await find('.item.current[data-item="short"]').filter({ hasText: "6–7, 54–56" }).waitFor();
  put("src/rows.txt", "Other\ntext\n");
  await reload.click();
  await find('[data-item="short"]').filter({ hasText: "Missing" }).waitFor();
  await find(".code .source").filter({ hasText: "Other" }).waitFor();
  assert.equal(await find(".code .range").count(), 0);
  await find('[data-item="short"] .itemLink').click();
  await find(".empty").filter({ hasText: "not in this version of src/rows.txt" }).waitFor();
  run(rvw, ["config", "unset", "viewer.refresh_ms"]);
  phase("repository indexes");
  await repositoryIndexes(page, {
    repo,
    put,
    agent,
    commit,
    cli: (...args) => run(rvw, args),
  });
  assert.deepEqual(errors, []);
}

export async function copyReferences(page, { repo, put, commit, agent }) {
  put("old.ts", "export function price() { return 4; }\n\n// member pricing\n// regular pricing\n");
  const base = commit();
  unlinkSync(join(repo, "old.ts"));
  put(
    "price.ts",
    "export function price() { return 5; }\n\n// member pricing\n// regular pricing\n",
  );
  put("call.ts", 'import { price } from "./price";\n\n// total\nprice();\n');
  put("note.md", "# Plan\n\nFirst paragraph.\n\nNext paragraph.");
  const head = commit();
  const review = agent("submit", {
    repo,
    base,
    head,
    title: "Copy locations",
    mode: "non_blocking",
    items: [{ path: "call.ts" }, { path: "note.md" }, { path: "price.ts" }],
  });
  const check = async (path, lines, hash = head) => {
    await page.evaluate(() => {
      window.copied = undefined;
    });
    await page.keyboard.press("l");
    await page.waitForFunction(() => window.copied !== undefined);
    assert.equal(
      await page.evaluate(() => window.copied),
      `${join(repo, path)}:${lines} @ ${hash}`,
    );
  };
  await page.goto(review.items[0].url);
  await page.locator(".code .source").first().waitFor();
  // Record every change to the path, however short, and every toast added.
  const file = page.locator(".path");
  const width = (await file.boundingBox()).width;
  await page.evaluate(() => {
    window.pathChanges = 0;
    window.mostToasts = 0;
    new MutationObserver(() => window.pathChanges++).observe(document.querySelector(".path"), {
      attributes: true,
      characterData: true,
      childList: true,
      subtree: true,
    });
    const messages = document.querySelector(".messages");
    new MutationObserver(() => {
      window.mostToasts = Math.max(window.mostToasts, messages.querySelectorAll(".brief").length);
    }).observe(messages, { childList: true });
  });
  const confirmation = page.locator(".messages[aria-live=polite] .brief");
  for (let i = 0; i < 3; i++) await file.click();
  await confirmation.filter({ hasText: `Copied ${join(repo, "call.ts")}` }).waitFor();
  assert.equal((await file.boundingBox()).width, width);
  await confirmation.waitFor({ state: "detached" });
  assert.deepEqual(await page.evaluate(() => [window.pathChanges, window.mostToasts]), [0, 1]);
  await page.locator(".code").focus();
  await check("call.ts", 1);
  await confirmation.filter({ hasText: `call.ts:1 @ ${head}` }).waitFor();
  assert.ok(await page.locator(".code").evaluate((el) => el === document.activeElement));
  await page.evaluate(() => {
    const clipboard = navigator.clipboard;
    const write = clipboard.write;
    clipboard.write = () => {
      clipboard.write = write;
      throw Error("Clipboard unavailable");
    };
  });
  await page.keyboard.press("l");
  await page.locator(".messages").getByText("Could not copy · Clipboard unavailable").waitFor();
  assert.equal(await confirmation.count(), 0);

  await page.locator("#row-1 code").dblclick();
  await point(page, "price();", "price");
  await check("call.ts", 4);
  await page.keyboard.press("Escape");
  await point(page, "price();", "price");
  async function drag(from, to, dx = 0, dy = 0) {
    await page.evaluate(() => getSelection().removeAllRanges());
    const start = await from.boundingBox();
    const end = await to.boundingBox();
    await page.mouse.move(start.x + 24, start.y + start.height / 2);
    await page.mouse.down();
    await page.mouse.move(end.x + dx, end.y + end.height / 2 + dy, { steps: 5 });
    await page.mouse.up();
  }
  const third = page.locator("#row-2 code");
  const fourth = page.locator("#row-3 code");
  await drag(third, fourth);
  await check("call.ts", 3);

  await page.goto(review.items[1].url);
  const paragraphs = page.locator(".document p");
  await drag(paragraphs.first(), paragraphs.last());
  await check("note.md", 3);
  await paragraphs.first().evaluate((p) => getSelection().selectAllChildren(p));
  await check("note.md", 3);
  await paragraphs.evaluateAll(([first, last]) =>
    getSelection().setBaseAndExtent(first, 0, last, 1),
  );
  await check("note.md", "3-5");
  await page.evaluate(() => getSelection().removeAllRanges());
  await paragraphs.last().hover();
  await check("note.md", 5);
  await page.goto(review.items[2].url);
  await page.locator(".base .word").filter({ hasText: "4" }).dblclick();
  await check("old.ts", 1, base);

  put("price.ts", "export function price() { return 6; }\n");
  agent("revise", {
    review_id: review.review_id,
    head: "WORKTREE",
    base: null,
    notes: "New price",
  });
  await news(page).click();
  await since(page, 1);
  await page.locator(".base .word").filter({ hasText: "5" }).dblclick();
  await check("price.ts", 1, head);
  await page.locator(".head .word").filter({ hasText: "6" }).dblclick();
  await check("price.ts", 1, "WORKTREE");

  // The second pane shows code of the repository that is open, and goes with it.
  const other = join(repo, "../other-prices");
  mkdirSync(other);
  writeFileSync(join(other, "pear.ts"), "const pear = 1;\n");
  const git = (...args) => execFileSync("git", ["-C", other, ...args]);
  git("init", "-q");
  git("add", ".");
  const author = ["-c", "user.name=Example", "-c", "user.email=test@example.invalid"];
  git(...author, "commit", "-qm", "Pears");
  const title = "Prices elsewhere";
  const elsewhere = agent("submit", {
    repo: other,
    head: "HEAD",
    title,
    mode: "non_blocking",
    items: [{ path: "pear.ts" }],
  });
  await page.goto(review.items[0].url);
  await point(page, "price();", "price");
  await page.keyboard.press("v");
  await page.locator(".secondPane .row").first().waitFor();
  await page.getByRole("button", { name: "Launcher", exact: true }).click();
  await page.locator(".entry").filter({ hasText: title }).locator("button").first().click();
  await page.locator('.code[aria-label="pear.ts"] .source').first().waitFor();
  assert.equal(await page.locator(".secondPane").count(), 0);
  agent("withdraw", { review_id: elsewhere.review_id });
}

// Each heading's bar collapses its section, up to the buttons at its right end.
async function panelHeadings(page, filter, include) {
  const arrows = [];
  for (const [section, content] of [
    [".reading", ".items"],
    [".files", ".tree"],
  ]) {
    const bar = page.locator(`${section} .cap`);
    const heading = bar.locator(".heading");
    const body = page.locator(content);
    const arrow = () => heading.locator("svg").evaluate((el) => getComputedStyle(el).rotate);
    const [outer, box, next] = await Promise.all(
      [bar, heading, bar.locator(".heading + button")].map((part) => part.boundingBox()),
    );
    assert.ok(Math.abs(box.x - outer.x) < 1 && Math.abs(box.height - outer.height) < 1);
    assert.ok(Math.abs(box.x + box.width - next.x) < 1);
    const open = await arrow();
    await page.mouse.click(box.x + box.width - 3, box.y + box.height - 3);
    await body.waitFor({ state: "hidden" });
    assert.equal(await heading.getAttribute("aria-expanded"), "false");
    const closed = await arrow();
    await heading.press("Enter");
    await body.waitFor();
    assert.equal(await heading.getAttribute("aria-expanded"), "true");
    assert.equal(await arrow(), open);
    arrows.push([open, closed]);
  }
  await page.getByRole("button", { name: /^Reading list \d+ of \d+ read$/ }).waitFor();
  assert.ok(!(await include.isVisible()));
  assert.deepEqual(arrows[0], arrows[1]);
  assert.notEqual(...arrows[0]);
  await filter.click({ position: { x: 3, y: 20 } });
  await include.waitFor();
  assert.ok(await page.locator(".tree").isVisible());
  await filter.click();
}

export async function filesPanel(page, repo, agent) {
  const folder = "main/java/org/messaging";
  const long = "IncomingMessageDeliveryConfirmationAndRetryPolicy.java";
  const short = "QueueDeliveryNotice.java";
  mkdirSync(join(repo, folder), { recursive: true });
  for (const name of [long, short]) writeFileSync(join(repo, folder, name), "class Queue {\n}\n");
  const two = [
    [1, 1],
    [2, 2],
  ];
  const review = agent("submit", {
    repo,
    head: "WORKTREE",
    title: "Message delivery",
    mode: "non_blocking",
    items: [long, short].map((name) => ({ path: `${folder}/${name}`, lines: two })),
  });
  await page.goto(review.items[0].url);
  const tree = page.locator(".tree");
  const directory = tree.locator(`[data-path="${folder}"]`);
  await tree.locator(".current").waitFor();
  assert.equal(await directory.locator(".cut").textContent(), folder);
  await directory.click();
  await tree.locator(".current").waitFor({ state: "detached" });
  await tree.press("ArrowRight");
  await tree.locator(".current").waitFor();
  assert.equal(await tree.locator(".current").getAttribute("aria-level"), "3");
  // A long name leaves the count and its button in view, and on top.
  const fold = page.locator(".items .fold").first();
  assert.ok(
    await fold.evaluate((el) => {
      const list = el.closest(".items");
      const { left, right, top, bottom } = el.getBoundingClientRect();
      const end = list.getBoundingClientRect().left + list.clientWidth;
      const over = document.elementFromPoint(left + 2, (top + bottom) / 2);
      return list.scrollWidth > list.clientWidth && right <= end + 1 && over === el;
    }),
  );
  // Nothing of the name shows through see-through colours, and the button looks
  // like the row beside it.
  const over = await page.evaluateHandle(() => {
    const { style } = document.documentElement;
    style.setProperty("--highlight", "rgb(255 0 0 / 30%)");
    style.setProperty("--panel", "rgb(0 255 0 / 30%)");
    style.setProperty("--paper", "rgb(0 0 255 / 30%)");
    // A panel like this lets it through, and the count has one colour.
    style.setProperty("--glow", "transparent");
    return style;
  });
  await fold.evaluate((el) =>
    Promise.allSettled(el.getAnimations({ subtree: true }).map((a) => a.finished)),
  );
  // The button can begin within a pixel, which then still shows the name.
  const box = await fold.boundingBox();
  const left = Math.ceil(box.x);
  const picture = (x, width) =>
    page.screenshot({
      clip: { x, y: Math.ceil(box.y), width, height: Math.floor(box.height) - 1 },
    });
  const inside = () => picture(left, Math.floor(box.width) - 1);
  const name = page.locator(".itemLink > .cut").first();
  const visibility = (value) =>
    name.evaluate((el, value) => {
      el.style.visibility = value;
    }, value);
  // The whole row lights up with the pointer on its box, and the count with it.
  const grounds = [];
  for (const at of [tree, page.locator(".item input").first()]) {
    await at.hover();
    const drawn = await inside();
    await visibility("hidden");
    assert.ok(drawn.equals(await inside()), "the name shows through the count");
    // The rounding of each layer can add up to a step or two.
    const [beside, under] = await page.evaluate(
      async (pictures) => {
        const canvas = new OffscreenCanvas(1, 1).getContext("2d");
        const colours = [];
        for (const picture of pictures) {
          const bytes = Uint8Array.from(atob(picture), (c) => c.charCodeAt(0));
          canvas.drawImage(await createImageBitmap(new Blob([bytes])), 0, 0);
          colours.push([...canvas.getImageData(0, 0, 1, 1).data]);
        }
        return colours;
      },
      [await picture(left - 3, 1), await picture(left + 1, 1)].map((p) => p.toString("base64")),
    );
    assert.ok(
      beside.every((v, i) => Math.abs(v - under[i]) <= 3),
      `the count on ${under} in a row of ${beside}`,
    );
    grounds.push(beside);
    await visibility("");
  }
  assert.ok(
    grounds[0].some((v, i) => Math.abs(v - grounds[1][i]) > 8),
    `the row is ${grounds[1]} with the pointer on its box, and ${grounds[0]} without`,
  );
  await over.evaluate((style) => {
    style.cssText = "";
  });
  for (const panel of [tree, page.locator(".items")]) {
    const tip = async (name) => {
      const label = panel.getByText(name, { exact: true });
      await label.hover({ position: { x: 5, y: 5 } });
      return label.evaluate((n) => n.closest("[title]")?.title);
    };
    assert.equal(await tip(short), undefined);
    // Keep the pointer on the same name while either end crosses the panel edge.
    const label = panel.getByText(short, { exact: true });
    const left = (await label.boundingBox()).x - (await panel.boundingBox()).x;
    const check = async (clipped) => {
      await page.evaluate(
        () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
      );
      assert.ok(await label.evaluate((el) => el.matches(":hover")));
      assert.equal(await label.getAttribute("title"), clipped ? `${folder}/${short}` : null);
    };
    await panel.evaluate((el, x) => {
      el.scrollLeft = x;
    }, left + 5);
    await check(true);
    await panel.evaluate((el) => {
      el.scrollLeft = 0;
    });
    await check(false);
    await panel.evaluate((el) => {
      el.style.maxWidth = "150px";
    });
    await check(true);
    // The name would fit here, but the count of its ranges covers the end.
    if (panel !== tree) {
      const { width } = await label.boundingBox();
      await panel.evaluate(
        (el, right) => {
          el.style.maxWidth = `${right}px`;
        },
        left + width + 5,
      );
      await check(true);
    }
    await panel.evaluate((el) => {
      el.style.maxWidth = "";
    });
    await check(false);
    assert.equal(await tip(long), `${folder}/${long}`);
    const end = await panel.evaluate((el) => {
      el.scrollLeft = el.scrollWidth;
      return el.scrollLeft > 0 && el.getBoundingClientRect().right;
    });
    const box = await panel.getByText(long, { exact: true }).boundingBox();
    assert.ok(end && box.x + box.width <= end + 1);
    await panel.evaluate((el) => {
      el.scrollLeft = 0;
    });
  }
  // The chosen row comes back into view beside a long name.
  for (const key of ["Home", "ArrowDown", "ArrowUp", "End"]) {
    await tree.evaluate((el) => {
      el.scrollLeft = el.scrollWidth;
    });
    await tree.press(key);
    await page.waitForFunction(() => {
      const panel = document.querySelector(".tree");
      const name = panel.querySelector(".cursor .cut")?.getBoundingClientRect();
      return name && name.left >= panel.getBoundingClientRect().left;
    });
  }
  // A lower window moves the tree only as far as the chosen row needs.
  const row = (await tree.locator(".cursor").boundingBox()).height;
  const tall = (rows) =>
    tree.evaluate((el, height) => {
      el.style.cssText = height ? `flex: none; height: ${height}px` : "";
      return new Promise((done) =>
        requestAnimationFrame(() => requestAnimationFrame(() => done(el.scrollTop))),
      );
    }, rows * row);
  await tall(5);
  await tree.press("Home");
  for (let i = 0; i < 4; i++) await tree.press("ArrowDown");
  assert.equal(await tall(5), 0);
  const lowered = await tall(4.5);
  assert.ok(Math.abs(lowered - row / 2) < 2, `${lowered}px for half of ${row}px`);
  await tall(0);
  // Clicking the current item, or a range of it, opens the folder of its file.
  for (const link of [".item.current .itemLink", ".rangeRow button"]) {
    // A reload of the tree can open it again.
    while (await tree.locator(".current").count()) await directory.click();
    await page.locator(link).first().click();
    await tree.locator(".current").waitFor();
  }
  const button = page.locator(".cap .filter");
  const include = page.getByLabel("Include", { exact: true });
  await panelHeadings(page, button, include);
  // A folder that was opened is still open after a filter.
  const opened = tree.locator('[data-path="src/plan.rs"]');
  await tree.locator('[data-path="src"]').click();
  await opened.waitFor();
  await button.click();
  await include.fill("Queue");
  await opened.waitFor({ state: "detached" });
  await include.fill("");
  await opened.waitFor();
  await include.fill("Queue");
  await button.click();
  await include.waitFor({ state: "hidden" });
  await page.keyboard.press("Shift+e");
  await include.waitFor();
  assert.equal(await include.inputValue(), "Queue");
  await page.keyboard.press("Escape");
  await include.waitFor({ state: "hidden" });
  await page.locator(".filter:focus").waitFor();
}
