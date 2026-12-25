import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { moveToName, point } from "./navigation.mjs";

// What a person reads in a list and what the keys act on there, and how `f`
// leaves the Find bar.
export async function listsAndFind(page, { repo, put, commit, agent }) {
  const deep = "packages/enterprise/integration/persistence/adapters/internal/generated";
  mkdirSync(join(repo, deep), { recursive: true });
  for (const n of [1, 2, 3])
    put(`${deep}/handler_${n}.ts`, `export class H${n} { handler(input: string) {} }\n`);
  const calls = Array.from({ length: 40 }, (_, i) => `chain(${i + 1});`);
  put("chain.ts", `function chain(a: number) {}\n${calls.join("\n")}\nobj.handler(1);\n`);
  put("run.sh", 'x=1\necho "$x-$x"\nqemu="$qemu$QEMU_SUFFIX"\n');
  commit();
  const { review_id, items } = agent("submit", {
    repo,
    head: "HEAD",
    mode: "non_blocking",
    items: [{ path: "chain.ts" }, { path: "run.sh" }],
  });
  const press = (key) => page.keyboard.press(key);
  const open = async ({ url, path }) => {
    await page.goto(url);
    await page.locator(`.code[aria-label="${path}"] .source`).first().waitFor();
  };
  const rows = page.locator(".usagePanel button[data-index]");
  const peek = page.locator(".peek");
  const peeks = (line) => peek.locator(".locationHeader").filter({ hasText: line }).waitFor();
  const uses = async () => {
    await open(items[0]);
    await point(page, "chain(1)", "chain");
    await press("w");
    await rows.first().waitFor();
  };

  // The end of a long path stays: the name of the file.
  await open(items[0]);
  await page.locator(".code").focus();
  await press("End");
  await point(page, "obj.handler", "handler");
  const names = (list) =>
    list.locator(".candidatePath .cut").evaluateAll((paths) =>
      paths.map((path) => {
        const name = document.createRange();
        const text = path.firstChild.firstChild ?? path.firstChild;
        name.setStart(text, text.data.lastIndexOf("/") + 1);
        name.setEnd(text, text.length);
        const [box, ink] = [path, name].map((part) => part.getBoundingClientRect());
        return (
          path.scrollWidth > path.clientWidth && ink.left >= box.left && ink.right <= box.right
        );
      }),
    );
  await page.locator(".signature .candidatePath").first().waitFor();
  assert.deepEqual(await names(page.locator(".signature")), [true, true, true]);
  await press("g");
  await page.locator(".definitionPanel .candidatePath").first().waitFor();
  assert.deepEqual(await names(page.locator(".definitionPanel")), [true, true, true]);

  // Another row takes Peek's place, also in the same file.
  await uses();
  await rows.nth(2).hover();
  await press("v");
  await peeks("line 4");
  await rows.nth(4).hover();
  await press("g");
  await page.locator(".code .row.active").filter({ hasText: "chain(5)" }).waitFor();
  await peek.waitFor({ state: "detached" });

  // A row with the keyboard focus counts only while it can be seen.
  await uses();
  await rows.nth(2).focus();
  await page.mouse.move(0, 0);
  await press("v");
  await peeks("line 4");
  await uses();
  await rows.nth(2).focus();
  await page.mouse.move(0, 0);
  // No further than that. The list draws only the rows near its view, and a row
  // that it takes away loses the focus.
  await rows.nth(2).evaluate((row) => {
    const { bottom, height } = row.getBoundingClientRect();
    const list = row.closest(".results");
    list.scrollTop += bottom - list.getBoundingClientRect().top + 2 * height;
  });
  try {
    await page.waitForFunction(() => {
      const row = document.activeElement;
      const list = document.querySelector(".usagePanel .results");
      const { top, height } = list.getBoundingClientRect();
      window.seen = {
        focus: row.dataset.index ?? row.tagName,
        below: row.getBoundingClientRect().bottom - top,
        scrolled: list.scrollTop,
        height,
        drawn: Array.from(list.querySelectorAll("[data-index]"), (el) => el.dataset.index).join(),
      };
      return window.seen.focus === "2" && window.seen.below < 0;
    });
  } catch (error) {
    error.message += ` The list was ${JSON.stringify(await page.evaluate(() => window.seen))}`;
    throw error;
  }
  await press("v");
  await peeks("line 1");

  // `f` has its own options, and gives back the ones from before.
  await open(items[0]);
  const bar = page.locator(".findBar");
  const query = bar.getByLabel("Search in the file");
  const finds = async (text, ...on) => {
    await bar.getByText(/[1-9]\d* \/ [1-9]|0 \/ [1-9]/).waitFor();
    assert.equal(await query.inputValue(), text);
    assert.deepEqual(await bar.locator("[aria-label][aria-pressed=true]").allTextContents(), on);
  };
  const regex = bar.getByLabel("Regular expression");
  await press("Control+f");
  await query.fill("CHAIN.[12]0");
  await regex.click();
  await finds("CHAIN.[12]0", ".*");
  // A button of the bar has the focus and the pointer.
  await press("f");
  await finds("CHAIN.[12]0", ".*");
  await point(page, "chain(9)", "chain");
  await press("f");
  await finds("chain", "Aa", "ab");
  await press("Escape");
  await bar.waitFor({ state: "detached" });
  await press("Control+f");
  await finds("CHAIN.[12]0", ".*");
  // Typing starts another search too, with what was chosen meanwhile.
  await point(page, "chain(9)", "chain");
  await page.locator(".code").focus();
  await press("f");
  await finds("chain", "Aa", "ab");
  await bar.getByLabel("Match case").click();
  await bar.getByLabel("Match case").click();
  await query.fill("chain.[12]0");
  await finds("chain.[12]0", "Aa", ".*");
  await press("Escape");

  // The results of *All files* stay when the bar closes, with nothing or something
  // in it before `f`, and go when the text is cleared.
  const found = page.locator(".locations").filter({ hasText: "Search · chain" });
  const all = bar.getByLabel("Search in all files");
  for (const [typed, close] of [
    ["", () => press("Escape")],
    ["obj", () => bar.getByLabel("Close search").click()],
  ]) {
    await open(items[0]);
    if (typed) {
      await press("Control+f");
      await query.fill(typed);
      await finds(typed);
      await press("Escape");
    }
    await point(page, "chain(9)", "chain");
    await press("f");
    await bar.getByRole("button", { name: "All files", exact: true }).click();
    await found.locator(".results button").first().waitFor();
    await close();
    await bar.waitFor({ state: "detached" });
    await press("F8");
    await page.locator(".code .row.active").filter({ hasText: "function chain" }).waitFor();
    assert.ok(await found.isVisible());
    await press("Control+Shift+F");
    assert.equal(await all.inputValue(), typed);
  }
  await all.fill("chain");
  await found.locator(".results button").first().waitFor();
  await all.fill("");
  await found.waitFor({ state: "detached" });
  await press("Escape");

  // In a shell, `$` reads the name after it, for the pointer and for a click.
  await open(items[1]);
  for (const [line, name, count] of [
    ['echo "$x', "x", 3],
    ['qemu="$qemu', "QEMU_SUFFIX", 1],
  ])
    for (const click of [false, true]) {
      const at = await moveToName(page, line, name, "head");
      if (click) await page.mouse.click(...at);
      await press("f");
      await bar.getByText(new RegExp(`[1-9] / ${count}$`)).waitFor();
      assert.equal(await query.inputValue(), name);
      await press("Escape");
      await press("Escape");
      await bar.waitFor({ state: "detached" });
    }
  agent("withdraw", { review_id });
}
