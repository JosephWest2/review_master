import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { frames, moveToName, point, rowGap } from "./navigation.mjs";
import { editorReady, routesApply } from "./responses.mjs";

// What a person reads in a list and what the keys act on there, and how `f`
// leaves the Find bar.
export async function listsAndFind(page, { repo, put, commit, agent }) {
  const deep = "packages/enterprise/integration/persistence/adapters/internal/generated";
  mkdirSync(join(repo, deep), { recursive: true });
  for (const n of [1, 2, 3])
    put(`${deep}/handler_${n}.ts`, `export class H${n} { handler(input: string) {} }\n`);
  const calls = Array.from({ length: 70 }, (_, i) => `chain(${i + 1});`);
  put("chain.ts", `function chain(a: number) {}\n${calls.join("\n")}\nobj.handler(1);\n`);
  const words = "some words of a long line ".repeat(20);
  put("prose.txt", `${`${words}\n\n`.repeat(300)}${words}the end\n`);
  put("far.ts", `${"\n".repeat(99)}export function farAway() {}\n${"\n".repeat(99)}`);
  put("run.sh", 'x=1\necho "$x-$x"\nqemu="$qemu$QEMU_SUFFIX"\n');
  put(
    "cost.ts",
    `class A {
  #cost = 1;
  set(cost: number) { this.#cost = cost; }
  has(x: object) { return #cost in x; }
  text() { return \`cost: \${this.#cost}\`; }
}
document.querySelector("#sidebar");
open("/docs#intro");
// fixes #1234
const css = \`
  #facade { color: red }
\`;
import { farAway } from "./far";
farAway();
`,
  );
  commit();
  const { review_id, items } = agent("submit", {
    repo,
    head: "HEAD",
    mode: "non_blocking",
    items: [{ path: "chain.ts" }, { path: "run.sh" }, { path: "cost.ts" }, { path: "prose.txt" }],
  });
  const press = (key) => page.keyboard.press(key);
  const open = async ({ url, path }) => {
    await page.goto(url);
    await page.locator(`.code[aria-label="${path}"] .source`).first().waitFor();
  };
  const rows = page.locator(".usagePanel button[data-index]");
  const peek = page.locator(".peek");
  const peeks = (line) => peek.locator(".locationHeader").filter({ hasText: line }).waitFor();
  // The list draws only the rows near its view, and those around the focus. None
  // of them may be moved in the page, which would take the focus away.
  const scrollOn = async (rows) => {
    await rows.nth(14).focus();
    await page.mouse.move(0, 0);
    await page.evaluate(() => {
      const row = document.activeElement;
      const list = row.closest(".results");
      const early = list.querySelector("button");
      Object.assign(window, { row, next: row.nextElementSibling, list, early });
    });
    for (const top of [1000, 300, 1000]) {
      await page.evaluate((top) => window.list.scrollTo(0, top), top);
      await frames(page);
    }
    const seen = await page.evaluate(() => ({
      focus: document.activeElement === window.row,
      next: window.next.isConnected,
      early: window.early.isConnected,
    }));
    assert.deepEqual(seen, { focus: true, next: true, early: false });
  };
  const tabsOn = async () => {
    await press("Tab");
    assert.ok(await page.evaluate(() => document.activeElement === window.next));
  };
  const uses = async () => {
    await open(items[0]);
    await point(page, "chain(1)", "chain");
    await press("w");
    await rows.first().waitFor();
  };

  const choices = async () => {
    await open(items[0]);
    await page.locator(".code").focus();
    await press("End");
    await point(page, "obj.handler", "handler");
  };

  // The end of a long path stays: the name of the file.
  await choices();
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
  const active = (text) => page.locator(".code .row.active").filter({ hasText: text }).waitFor();
  await active("chain(5)");
  await peek.waitFor({ state: "detached" });
  // After Back the list goes on from the row the reader is at.
  await page.mouse.move(0, 0);
  await press("F8");
  await active("chain(6)");
  await press("Alt+ArrowLeft");
  await active("chain(5)");
  await press("F8");
  await active("chain(6)");

  // A row with the keyboard focus counts only while it can be seen.
  await uses();
  await rows.nth(2).focus();
  await page.mouse.move(0, 0);
  await press("v");
  await peeks("line 4");
  await uses();
  await scrollOn(rows);
  await press("v");
  await peeks("line 1");
  await uses();
  await scrollOn(rows);
  await tabsOn();
  // The focus stays on the same use when the list changes, or else on the list.
  const more = page.getByRole("button", { name: "More uses" });
  const count = (text) => page.locator(".usagePanel .locationCount").getByText(text).waitFor();
  const focused = async (selector) =>
    page.waitForFunction((selector) => document.activeElement.matches(selector), selector);
  await uses();
  const partial = page.getByRole("status").filter({ hasText: /places · and more/ });
  await partial.waitFor();
  await more.press("Enter");
  await count("70");
  await partial.waitFor({ state: "detached" });
  await focused(".usageResults");
  // Only until the focus leaves it. A press on it then leaves the code focused.
  await page.locator(".code").focus();
  await page.locator(".usageFile").first().click();
  await focused(".code");
  await rows.nth(5).focus();
  await press("w");
  await more.waitFor();
  await focused("[data-index='5']");
  // A row that had the focus before the button does not get it back.
  await more.press("Enter");
  await count("70");
  await focused(".usageResults");
  // The rest also comes when the reader scrolls to the end.
  await uses();
  await more.waitFor();
  await rows.nth(5).focus();
  await page.locator(".usageResults").evaluate((list) => list.scrollTo(0, list.scrollHeight));
  await count("70");
  await focused("[data-index='5']");

  // A line on the way to Peek does not count while code is marked in the reader.
  await open(items[0]);
  await point(page, "chain(9)", "chain");
  await press("v");
  await peek.locator(".excerpt").waitFor();
  await page.mouse.dblclick(...(await moveToName(page, "chain(3)", "chain", "head")));
  const heading = await peek.locator(".locationHeader").boundingBox();
  await page.mouse.move(heading.x + heading.width / 2, heading.y + 4, { steps: 9 });
  await press("c");
  await page.locator(".blurbTitle b").getByText("head line 4 · 1–5").waitFor();
  await press("Escape");
  // Nor on a way there through the sidebar.
  const [, across] = await moveToName(page, "chain(6)", "chain", "head");
  await page.mouse.move(60, across, { steps: 9 });
  await page.mouse.move(60, heading.y + 4);
  await page.mouse.move(heading.x + heading.width / 2, heading.y + 4, { steps: 9 });
  await press("c");
  await page.locator(".blurbTitle b").getByText("head line 4 · 1–5").waitFor();
  await press("Escape");
  await page.route("**/owner/open_editor", (route) => route.fulfill({ body: "" }));
  await routesApply(page);
  await editorReady(page);
  const edited = page.waitForRequest("**/owner/open_editor");
  await press("o");
  assert.equal((await edited).postDataJSON().line, 4);
  await page.unroute("**/owner/open_editor");
  // Over the heading there is no name to act on.
  await press("w");
  await page.getByText("Point at a name in Peek.", { exact: true }).waitFor();
  assert.ok(await peek.isVisible());
  // A name that was clicked in Peek stays when a line number or the heading is
  // pressed, and goes on a press on blank space.
  const bar = page.locator(".findBar");
  const field = bar.getByLabel("Search in the file");
  const lineOfPeek = peek.locator(".excerpt [data-line]").first();
  const { width } = await lineOfPeek.boundingBox();
  for (const [name, x] of [
    ["function", 9],
    ["chain", width - 30],
  ]) {
    await lineOfPeek.getByText("function", { exact: true }).click();
    await lineOfPeek.click({ position: { x, y: 9 } });
    if (name === "function") await page.mouse.click(heading.x + heading.width / 2, heading.y + 4);
    await moveToName(page, "chain(12)", "chain", "head");
    await press("f");
    await field.waitFor();
    assert.equal(await field.inputValue(), name);
    await press("Escape");
  }
  // The marked lines count while a part of them can be seen, also without the first.
  await page.mouse.click(...(await moveToName(page, "chain(3)", "chain", "head")));
  await page.keyboard.down("Shift");
  await page.mouse.click(...(await moveToName(page, "chain(9)", "chain", "head")));
  await page.keyboard.up("Shift");
  for (const [top, says] of [
    ["chain(7)", /head lines 4–10 /],
    ["chain(11)", "Point at a line or jump to one first."],
  ])
    for (const key of ["c", "p"]) {
      await moveToName(page, "chain(12)", "chain", "head");
      const row = page.locator(".code .row").filter({ hasText: top });
      await row.evaluate((row) => row.scrollIntoView({ block: "start" }));
      await frames(page);
      await page.mouse.move(heading.x + heading.width / 2, heading.y + 4, { steps: 9 });
      await press(key);
      await page.getByText(says).waitFor();
      await press("Escape");
    }

  // End shows all of a last line that fills several rows.
  await open(items[3]);
  await press("y");
  await page.locator(".code.wrap").waitFor();
  await press("End");
  await active("the end");
  assert.ok((await rowGap(page)) <= 0, "a gap between wrapped rows");
  await frames(page);
  const [end, pane] = [page.locator(".code .row.active"), page.locator(".code")];
  const below = async () => {
    const [row, box] = [await end.boundingBox(), await pane.boundingBox()];
    return row.y + row.height - box.y - box.height;
  };
  assert.ok((await below()) < 1, `the last line ends ${await below()}px below the code`);
  await press("y");
  // Below the last line of a short file no row shows, until Tab brings the focus.
  await open(items[1]);
  const blank = await pane.boundingBox();
  await page.mouse.move(blank.x + 300, blank.y + blank.height - 60);
  await end.waitFor({ state: "detached" });
  await press("Tab");
  await press("Shift+Tab");
  await end.waitFor();

  // `f` has its own options, and gives back the ones from before.
  await open(items[0]);
  const finds = async (text, ...on) => {
    await bar.getByText(/[1-9]\d* \/ [1-9]|0 \/ [1-9]/).waitFor();
    assert.equal(await field.inputValue(), text);
    assert.deepEqual(await bar.locator("[aria-label][aria-pressed=true]").allTextContents(), on);
  };
  const regex = bar.getByLabel("Regular expression");
  await press("Control+f");
  await field.fill("CHAIN.[12]0");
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
  await field.fill("chain.[12]0");
  await finds("chain.[12]0", "Aa", ".*");
  await press("Escape");

  // The results of *All files* stay when the bar closes, with nothing or something
  // in it before `f`. They go with the next press, and when the text is cleared.
  const found = page.locator(".locations").filter({ hasText: "Search · chain" });
  const all = bar.getByLabel("Search in all files");
  for (const [typed, close, key] of [
    ["", () => press("Escape"), "Escape"],
    ["obj", () => bar.getByLabel("Close search").click(), "q"],
  ]) {
    await open(items[0]);
    if (typed) {
      await press("Control+f");
      await field.fill(typed);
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
    // A card takes the first press alone.
    await point(page, "chain(3)", "chain");
    await page.locator(".signature").waitFor();
    await press(key);
    await page.locator(".signature").waitFor({ state: "detached" });
    assert.ok(await found.isVisible());
    await press(key);
    await found.waitFor({ state: "detached" });
    await press("Control+Shift+F");
    assert.equal(await all.inputValue(), typed);
  }
  await all.fill("chain");
  await found.locator(".results button").nth(20).waitFor();
  await scrollOn(found.locator(".results button"));
  await tabsOn();
  // Other results are there at once, also where the last ones were scrolled down.
  await all.fill("handler");
  const others = page.locator(".locations").filter({ hasText: "Search · handler" });
  await others.locator(".results button").first().waitFor();
  // A path that is too long for its column keeps the name of the file.
  const path = others.locator(".results bdi").filter({ hasText: "handler_1.ts" });
  await path.waitFor();
  const cut = await path.evaluate((path) => {
    const [text, cell] = [path, path.parentElement].map((el) => el.getBoundingClientRect());
    return [cell.left - text.left, text.right - cell.right];
  });
  assert.ok(cut[0] > 0 && cut[1] < 1, `${cut} px cut off at the start and end`);
  // In a narrow window the files cover the code, and go before the list there.
  await press("Escape");
  await page.setViewportSize({ width: 700, height: 700 });
  const files = page.getByRole("tree", { name: "Files" });
  await press("e");
  await files.waitFor();
  await press("Escape");
  await files.waitFor({ state: "hidden" });
  assert.ok(await others.isVisible());
  await page.setViewportSize({ width: 1440, height: 900 });
  await press("Control+Shift+F");
  await all.fill("");
  await others.waitFor({ state: "detached" });
  await press("Escape");

  // In a shell, `$` reads the name after it, for the pointer and for a click.
  for (const [item, line, name, query, count] of [
    [1, 'echo "$x', "x", "x", 3],
    [1, 'qemu="$qemu', "QEMU_SUFFIX", "QEMU_SUFFIX", 1],
  ])
    for (const click of [false, true]) {
      await open(items[item]);
      const at = await moveToName(page, line, name, "head");
      if (click) await page.mouse.click(...at);
      await press("f");
      await bar.getByText(new RegExp(`[1-9] / ${count}$`)).waitFor();
      assert.equal(await field.inputValue(), query);
    }
  // The `#` belongs to a private name, and not to a word in text.
  await open(items[2]);
  for (const [line, name, count] of [
    ["#cost = 1", "#cost", 4],
    ["this.#cost = cost", "#cost", 4],
    ["#cost in x", "#cost", 4],
    [`\${this.#cost}`, "#cost", 4],
    ["#sidebar", "sidebar", 1],
    ["/docs#intro", "intro", 1],
    ["fixes #1234", "1234", 1],
    ["#facade {", "facade", 1],
  ]) {
    await (name === "#cost" ? point : moveToName)(page, line, name, "head");
    await press("f");
    await bar.getByText(new RegExp(`[1-9] / ${count}$`)).waitFor();
    assert.equal(await field.inputValue(), name);
    await press("Escape");
  }

  // Find that was opened since does not cover the line that Back goes to.
  await point(page, "farAway();", "farAway");
  await press("g");
  const far = page.locator('.code[aria-label="far.ts"]');
  const target = far.locator(".row.active").filter({ hasText: "farAway" });
  await target.waitFor();
  await page.locator(".items").getByText("chain.ts").first().click();
  await far.waitFor({ state: "detached" });
  await page.locator(".code .source").first().waitFor();
  await press("Control+f");
  await field.waitFor();
  await page.locator(".code").focus();
  await press("Alt+ArrowLeft");
  await target.waitFor();
  const [line, view] = [await target.boundingBox(), await far.boundingBox()];
  assert.ok(line.y > view.y - 1, `the line is at ${line.y}, the code starts at ${view.y}`);

  // The list goes with the code of a file that cannot be read. F8 still works.
  await choices();
  await press("g");
  await page.locator(".definitionPanel button.candidateRow").first().waitFor();
  const read = "**/owner/file_rows";
  await page.route(read, (route) => route.fulfill({ status: 500, body: "{}" }));
  await routesApply(page);
  await press("F8");
  await page.locator(".empty").getByText("F8 goes on to the next result.").waitFor();
  await page.unroute(read);
  agent("withdraw", { review_id });
}
