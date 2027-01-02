import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { closeSecond, frames, moveToName, point, rowGap } from "./navigation.mjs";
import { routesApply } from "./responses.mjs";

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
  put("pipe.h", "#define PIPE_BUF\t4096\t/* bytes\tat once */\n");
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
  const second = page.locator(".secondPane");
  const shows = (line) => second.locator(".secondHead").filter({ hasText: line }).waitFor();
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
  // Once that list is scrolled away, a key is for the name that the keys went to.
  await page.mouse.move(1, 1);
  await press("Home");
  await page.locator(".code .row.active").getByText("function chain").waitFor();
  await press("ArrowRight");
  await press("v");
  await second.locator(".secondHead").filter({ hasText: "chain.ts" }).waitFor();

  // Another row takes the place of what the second pane shows, also in the same file.
  await uses();
  await rows.nth(2).hover();
  await press("v");
  await shows("line 4");
  await rows.nth(4).hover();
  await press("g");
  const active = (text) => page.locator("#source .row.active").filter({ hasText: text }).waitFor();
  await active("chain(5)");
  await shows("line 4");
  await closeSecond(page);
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
  await shows("line 4");
  await uses();
  await scrollOn(rows);
  await press("v");
  await shows("line 1");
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

  // A line on the way to the second pane does not count while code is marked.
  await open(items[0]);
  await point(page, "chain(9)", "chain");
  await press("v");
  await second.locator(".currentRange").waitFor();
  await page.mouse.dblclick(...(await moveToName(page, "chain(3)", "chain", "head")));
  const heading = await second.locator(".secondHead").boundingBox();
  const toHeading = () =>
    page.mouse.move(heading.x + heading.width / 2, heading.y + 4, { steps: 9 });
  await toHeading();
  await press("c");
  await page.locator(".blurbTitle b").getByText("head line 4 · 1–5").waitFor();
  await press("Escape");
  // The marked lines count while a part of them can be seen, also without the first.
  await page.mouse.click(...(await moveToName(page, "chain(3)", "chain", "head")));
  await page.keyboard.down("Shift");
  await page.mouse.click(...(await moveToName(page, "chain(9)", "chain", "head")));
  await page.keyboard.up("Shift");
  for (const key of ["c", "p"]) {
    await moveToName(page, "chain(12)", "chain", "head");
    const row = page.locator("#source .row").filter({ hasText: "chain(7)" });
    await row.evaluate((row) => row.scrollIntoView({ block: "start" }));
    await frames(page);
    await toHeading();
    await press(key);
    await page.getByText(/head lines 4–10 /).waitFor();
    await press("Escape");
  }
  await press("q");

  const bar = page.locator(".findBar");
  const field = bar.getByLabel("Search in the file");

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
  // The arrow keys choose a result and open nothing. Enter opens it, and then the
  // next one. A screen reader follows the choice from the field.
  await all.fill("handler(");
  const row = (at) => page.locator(`.results [role=option][aria-selected=true]:nth-child(${at})`);
  const current = (text) =>
    page.waitForFunction(
      (text) => String([...(CSS.highlights.get("current-match") ?? [])]) === text,
      text,
    );
  await page
    .locator(".results button mark")
    .getByText("handler(", { exact: true })
    .nth(3)
    .waitFor();
  const before = await page.locator(".code").getAttribute("aria-label");
  await press("ArrowDown");
  await press("ArrowUp");
  await row(1).waitFor();
  await press("ArrowDown");
  await press("ArrowDown");
  await press("ArrowUp");
  await row(2).waitFor();
  assert.equal(await all.getAttribute("aria-activedescendant"), await row(2).getAttribute("id"));
  assert.equal(await page.locator(".code").getAttribute("aria-label"), before);
  const paths = await page
    .locator(".results button")
    .evaluateAll((rows) => rows.map((row) => row.title.split(" · ")[0]));
  for (const [keys, at] of [
    [["Enter"], 2],
    [["Enter"], 3],
    [["ArrowUp", "F8"], 2],
  ]) {
    for (const key of keys) await press(key);
    await row(at).waitFor();
    await page.locator(`.code[aria-label="${paths[at - 1]}"]`).waitFor();
    await current("handler(");
  }
  // A long line is cut so that its match shows. Another place takes the mark away.
  await all.fill("THE.END");
  await bar.getByLabel("Regular expression").click();
  const late = page.locator(".results button mark").getByText("the end", { exact: true });
  await late.waitFor();
  const whole = await late.evaluate((mark) => {
    const [ink, cell] = [mark, mark.closest("code")].map((el) => el.getBoundingClientRect());
    return ink.left >= cell.left && ink.right <= cell.right + 1;
  });
  assert.ok(whole, "the match is cut off");
  await all.focus();
  await press("ArrowDown");
  await press("ArrowDown");
  await row(1).waitFor();
  await press("Enter");
  await bar.getByLabel("Regular expression").click();
  await page.locator(".items").getByText("run.sh").first().click();
  await current("");
  // The keys count that come before the results.
  await all.evaluate((field) => {
    field.focus();
    field.value = "chain(";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    for (const key of ["ArrowDown", "ArrowDown", "ArrowDown", "Enter"])
      field.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
  });
  await row(3).waitFor();
  await active("chain(2)");
  await current("chain(");
  // Other places in the same file take the mark away: a definition, a line in view or
  // out of it, and a match of Find, also when Find closes.
  const again = async (at, line) => {
    await press("Control+Shift+F");
    for (let i = 0; i < at; i++) await press("ArrowDown");
    await press("Enter");
    await active(line);
    await current("chain(");
    await press("Escape");
  };
  await press("Escape");
  await point(page, "chain(3)", "chain");
  await press("g");
  await current("");
  // A mark out of view is there again at the start.
  const unmarked = async () => {
    await press("Home");
    await active("function chain");
    await frames(page);
    await current("");
  };
  for (const line of ["5", "71"]) {
    await again(1, "function chain");
    await press("Control+g");
    await page.getByRole("dialog", { name: "Go to line" }).locator("input").fill(line);
    await press("Enter");
    await active(`chain(${line - 1})`);
    await unmarked();
  }
  // Find starts at the result that was opened.
  await again(3, "chain(2)");
  await press("Control+f");
  await finds("chain(");
  await press("Enter");
  await bar.getByText("3 / 71").waitFor();
  await field.fill("obj");
  await finds("obj");
  await press("Enter");
  await current("obj");
  await press("Escape");
  await unmarked();
  // A row reads in the order of the file, also with tabs in it.
  await press("Control+Shift+F");
  // So does one whose match ends in a blank.
  for (const text of ["4096", "#define "]) {
    await all.fill(text);
    const tabbed = page.locator(".results button code").filter({ hasText: "PIPE_BUF" });
    await tabbed.locator("mark").getByText(text.trim(), { exact: true }).waitFor();
    const seen = await tabbed.evaluate((code) => {
      const nodes = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
      const letters = [];
      for (let text = nodes.nextNode(); text; text = nodes.nextNode())
        for (let i = 0; i < text.length; i++) {
          const range = document.createRange();
          range.setStart(text, i);
          range.setEnd(text, i + 1);
          letters.push([range.getBoundingClientRect().left, text.data[i]]);
        }
      letters.sort(([a], [b]) => a - b);
      return letters.map(([, letter]) => letter).join("");
    });
    const row = seen.replace(/\s/g, " ");
    assert.equal(row, "#define PIPE_BUF 4096 /* bytes at once */");
  }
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

  // So does a change that the keys go to.
  put("run.sh", `x=1\n${"\n".repeat(20)}echo "$x"\n`);
  commit();
  const changed = agent("submit", {
    repo,
    base: "HEAD~1",
    head: "HEAD",
    mode: "non_blocking",
    items: [{ path: "run.sh" }],
  });
  await open(changed.items[0]);
  await press("Control+Shift+F");
  await all.fill("x=1");
  await press("Enter");
  await current("x=1");
  await press("Escape");
  await press("Alt+ArrowDown");
  await current("");
  agent("withdraw", { review_id: changed.review_id });
}
