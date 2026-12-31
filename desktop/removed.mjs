import assert from "node:assert/strict";
import { mkdirSync, readdirSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { frames, moveToName, point } from "./navigation.mjs";
import { comparison, layout, routesApply, setLayout, since } from "./responses.mjs";

// What is open or marked stays while other files change, and the page goes on
// after it. The code is on screen in every frame of that.
async function keepsReading(page, change) {
  const row = page.locator(".code .row").filter({ hasText: "pick(18)" });
  let n = 1;
  const found = () => {
    const next = page.waitForResponse(
      async (r) => r.url().endsWith("/owner/explore") && !!(await r.json()).exploration_id,
      { timeout: 12000 },
    );
    change(++n);
    return next;
  };
  await page.evaluate(() => {
    window.gone = 0;
    const look = () => {
      if (!document.querySelector(".code .row")) window.gone++;
      if (window.gone !== undefined) requestAnimationFrame(look);
    };
    look();
  });
  const { x, y, height } = await row.boundingBox();
  for (const [key, open] of [["", ".signature"], ["w", ".usagePanel"], ["drag"]]) {
    if (key === "drag") {
      await page.mouse.move(x + 100, y + height / 2);
      await page.mouse.down();
      await page.mouse.move(x + 200, y + height / 2, { steps: 4 });
      await page.mouse.up();
    } else {
      await point(page, "pick(18)", "pick");
      await page.locator(".signature").filter({ hasText: "pick" }).waitFor();
      if (key) await page.keyboard.press(key);
      await page.locator(open).first().waitFor();
    }
    const version = page.url();
    await found();
    await found();
    // The answer is there before the page acts on it.
    await page.waitForTimeout(100);
    assert.equal(page.url(), version, key);
    if (open) assert.equal(await page.locator(open).count(), 1, open);
    await page.keyboard.press("Escape");
    await page.mouse.move(0, 0);
    await page.waitForURL((url) => url.href !== version, { timeout: 12000 });
    await row.waitFor();
  }
  // A name that was clicked does not hold the page. What opens while it reads ahead
  // does, and the version on screen gets its index back.
  await page.mouse.click(...(await point(page, "pick(18)", "pick")));
  await page.mouse.move(0, 0);
  const moves = [];
  const listen = (r) => r.postDataJSON()?.follows && moves.push(r.postDataJSON());
  page.on("request", listen);
  const rows = Promise.withResolvers();
  const hold = async (route) => {
    await rows.promise;
    await route.continue();
  };
  await page.route("**/owner/file_rows", hold);
  await routesApply(page);
  const ahead = page.waitForRequest("**/owner/file_rows", { timeout: 12000 });
  change(++n);
  await ahead;
  const stayed = page.url();
  await point(page, "pick(18)", "pick");
  await page.keyboard.press("w");
  await page.locator(".usagePanel").waitFor();
  const back = page.waitForRequest((r) => r.postDataJSON()?.follows);
  rows.resolve();
  await back;
  assert.equal(moves[1].follows, moves[0].from.exploration_id);
  assert.equal(page.url(), stayed);
  page.off("request", listen);
  await page.unroute("**/owner/file_rows", hold);
  await page.keyboard.press("Escape");
  await page.mouse.move(0, 0);
  // A jump asked for while the index is not finished waits for it.
  const ready = Promise.withResolvers();
  await page.route("**/owner/navigation", async (route) => {
    await ready.promise;
    await route.continue();
  });
  await page.route("**/owner/file_rows", async (route) => {
    const response = await route.fetch();
    const [rows, tail] = (await response.text()).trim().split("\n");
    if (!tail) return route.fulfill({ response });
    const links = JSON.parse(tail);
    links.head = { links: [], pending: true, incomplete: true, next: null };
    await route.fulfill({ response, body: `${rows}\n${JSON.stringify(links)}\n` });
  });
  await routesApply(page);
  const before = page.url();
  // The new version is on screen once it asks for its links.
  const shown = page.waitForRequest(
    (r) =>
      r.url().endsWith("/owner/navigation") && !before.includes(r.postDataJSON().exploration_id),
    { timeout: 12000 },
  );
  change(++n);
  await shown;
  await moveToName(page, "pick(18)", "pick", "head");
  await page.keyboard.press("g");
  const version = page.url();
  const place = await page.locator("footer").textContent();
  await found();
  await found();
  await page.waitForTimeout(100);
  assert.equal(page.url(), version, "jump");
  ready.resolve();
  await page.waitForFunction(
    (place) => document.querySelector("footer").textContent !== place,
    place,
  );
  await page.unroute("**/owner/navigation");
  await page.unroute("**/owner/file_rows");
  const gone = await page.evaluate(() => {
    const { gone } = window;
    window.gone = undefined;
    return gone;
  });
  assert.equal(gone, 0, "frames without code");
}

// A list that is slow to come. The old one stays until then, and a newer version waits.
async function readsSlowly(page, { dir, put, file, tree, stays }) {
  const url = "**/owner/file_tree";
  const loading = page.locator(".files .late");
  const starts = [];
  let gate = Promise.withResolvers();
  const slow = async (route) => {
    const input = route.request().postDataJSON();
    // The other requests are for a step to the next file.
    if (input.folders) {
      starts.push(input.exploration_id);
      await gate.promise;
    }
    // The page can have given it up.
    await route.continue().catch(() => {});
  };
  const moved = async (change) => {
    const before = page.url();
    change();
    await page.waitForURL((url) => url.href !== before, { timeout: 12000 });
  };
  await page.route(url, slow);
  await routesApply(page);
  // In this order, because the page can look in between.
  put("many/00.js", ["1;"]);
  rmSync(join(dir, "many/55.js"));
  await loading.waitFor({ timeout: 12000 });
  await stays(0);
  assert.equal(await file("many/55.js").count(), 1, "half a list");
  await moved(() => put("many/001.js", ["1;"]));
  await moved(() => put("many/002.js", ["1;"]));
  assert.equal(starts.length, 1, "a read was given up");
  await loading.waitFor();
  gate.resolve();
  await loading.waitFor({ state: "detached" });
  // Three came above, and one went further down.
  await stays(3);
  assert.equal(await file("many/55.js").count(), 0);
  assert.equal(starts.length, 2);
  // The read under way ends before the rows of another comparison are there. The list
  // is still the old one.
  const rows = Promise.withResolvers();
  const hold = (route) => rows.promise.then(() => route.continue());
  gate = Promise.withResolvers();
  await moved(() => rmSync(join(dir, "many/56.js")));
  await loading.waitFor();
  await page.route("**/owner/file_rows", hold);
  await routesApply(page);
  const asked = page.waitForRequest("**/owner/file_rows");
  await page.keyboard.press("d");
  await asked;
  gate.resolve();
  await file("many/56.js").waitFor({ state: "detached" });
  assert.equal(await loading.count(), 1, "the old marks have no sign");
  rows.resolve();
  await loading.waitFor({ state: "detached" });
  await page.unroute("**/owner/file_rows", hold);
  // One that a person chose does not wait.
  gate = Promise.withResolvers();
  await moved(() => put("second.js", ["2;"]));
  await loading.waitFor();
  const other = page.waitForRequest((r) => r.url().endsWith("/file_tree"));
  await page.keyboard.press("d");
  await other;
  await loading.waitFor();
  gate.resolve();
  await loading.waitFor({ state: "detached" });
  await page.unroute(url, slow);
  // A search for the text of files can take longer than their names.
  const panel = page.getByRole("button", { name: "Filter", exact: true });
  await panel.click();
  const contains = page.getByLabel("Contains", { exact: true });
  const counts = tree.getByRole("treeitem").first().locator(".count");
  // It ends after the names, and the folders count its matches.
  const names = page.waitForResponse(url);
  const late = async (route) => {
    await (await names).finished();
    await tree.locator(".file").nth(1).waitFor({ state: "detached" });
    await route.continue();
  };
  await page.route("**/owner/search", late);
  await contains.fill("2;");
  await file("second.js").waitFor();
  assert.equal(await counts.textContent(), "1");
  await page.unroute("**/owner/search", late);
  await page.locator(".files .hint").filter({ hasNotText: "Loading" }).waitFor();
  let searches = 0;
  const found = Promise.withResolvers();
  const search = (route) => {
    searches++;
    return found.promise.then(() => route.continue()).catch(() => {});
  };
  await page.route("**/owner/search", search);
  await routesApply(page);
  await moved(() => put("text.js", ["2;"]));
  await loading.waitFor();
  await moved(() => put("fresh.js", ["3;"]));
  assert.equal(searches, 1, "a search was given up");
  found.resolve();
  await file("text.js").waitFor();
  await loading.waitFor({ state: "detached" });
  await page.unroute("**/owner/search", search);
  // The first of several pages does not have them all either. One read gives them. Only
  // a filter still has several. The page gives up the read without one that comes before.
  const offsets = [];
  const pages = async (route) => {
    const input = route.request().postDataJSON();
    if (input.include) offsets.push(input.offset);
    const limit = input.include ? 10 : input.limit;
    await route.continue({ postData: { ...input, limit } }).catch(() => {});
  };
  await page.route(url, pages);
  await contains.fill("");
  await page.getByLabel("Include", { exact: true }).fill("*");
  // While pages are to come it also says "Loading…".
  await page
    .locator(".files .hint")
    .filter({ hasText: /^\s*(\d+)\/\1 files\s*$/ })
    .waitFor();
  const many = page.getByRole("treeitem", { name: "many" }).locator(".count");
  await many.filter({ hasText: `${readdirSync(join(dir, "many")).length}` }).waitFor();
  const tens = Array.from({ length: offsets.length }, (_, i) => 10 * i);
  assert.ok(offsets.length > 5, `${offsets.length} pages`);
  assert.deepEqual(offsets, tens, "not one read");
  await page.unroute(url, pages);
  // A read that hears nothing for a minute does not hold up the newest version. One
  // that hears of a page goes on.
  await page.evaluate(() => {
    window.clock = Date.now;
  });
  const later = () =>
    page.evaluate(() => {
      const now = Date.now;
      Date.now = () => now() + 61_000;
    });
  const first = Promise.withResolvers();
  let asks = 0;
  let hears = false;
  // Without its route a request would go on.
  const silent = async (route) => {
    const input = route.request().postDataJSON();
    if (hears) return route.continue();
    if (input.offset) return;
    asks++;
    await first.promise;
    await route.continue({ postData: { ...input, limit: 10 } }).catch(() => {});
  };
  await page.route(url, silent);
  await moved(() => put("text.js", ["4;"]));
  await loading.waitFor();
  await later();
  const second = page.waitForRequest((r) => !!r.postDataJSON()?.offset);
  first.resolve();
  await second;
  const all = readdirSync(join(dir, "many")).length;
  assert.equal(await many.textContent(), `${all}`, "a page took the place of all files");
  await moved(() => put("text.js", ["5;"]));
  await moved(() => put("text.js", ["6;"]));
  assert.equal(asks, 1, "a read that hears was given up");
  hears = true;
  await later();
  await moved(() => put("aaa.js", ["7;"]));
  await file("aaa.js").waitFor();
  await loading.waitFor({ state: "detached" });
  await page.unroute(url, silent);
  await page.evaluate(() => {
    Date.now = window.clock;
  });
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  await panel.click();
  await loading.waitFor({ state: "detached" });
}

// While the page stays on its version it says so, and who looks for a file or a
// text finds what is there now.
async function tellsOfNewer(page, { dir, put }) {
  const text = (n) => [`export function far() { return ${n}; }`];
  put("far.js", text(1));
  // The use is low enough to stay in view below the bar for a search.
  put("near.js", ['import { far } from "./far.js";', "", "", "", "far();"]);
  const file = (name) => page.locator(`.file[data-path="${name}"]`);
  const near = page.locator('.code[aria-label="near.js"] .row').filter({ hasText: "far();" });
  // A screen reader is told of what comes into an element that was there before.
  const status = page.locator(".otherFiles");
  const notice = status.locator(".banner").filter({ hasText: "the version before" });
  const opens = async (key, open) => {
    await file("near.js").click({ timeout: 12000 });
    await near.waitFor();
    await point(page, "far();", "far");
    await page.keyboard.press(key);
    await page.locator(open).first().waitFor();
  };
  // The second pane goes on with the page, and says that its file is another one now.
  const second = page.locator(".secondPane");
  await opens("v", ".secondPane");
  put("far.js", text(4));
  await second.filter({ hasText: "return 4" }).waitFor({ timeout: 12000 });
  await second.getByText("Changed since you opened it").waitFor();
  await page.keyboard.press("q");
  await second.waitFor({ state: "detached" });
  // The rows of a list that is old by now.
  await opens("w", ".usagePanel");
  const { y } = await near.boundingBox();
  const told = await status.elementHandle({ timeout: 1000 });
  put("far.js", text(2));
  await notice.waitFor({ timeout: 12000 });
  assert.equal((await near.boundingBox()).y, y, "the notice moved the code");
  assert.ok(await page.locator(".code").evaluate((el) => el === document.activeElement));
  assert.ok(await notice.evaluate((el) => el.scrollHeight <= el.clientHeight), "cut off");
  assert.equal(await page.locator(".usagePanel").count(), 1);
  // It leaves the first line of a narrow pane readable.
  const covers = await notice.evaluate((el) => {
    const pane = el.closest("main");
    pane.style.maxWidth = "440px";
    const part = el.offsetWidth / pane.offsetWidth;
    pane.style.maxWidth = "";
    return part;
  });
  assert.ok(covers < 0.5, `the notice covers ${covers} of a narrow pane`);
  assert.ok(await told.evaluate((el) => el.role === "status" && !!el.textContent));
  const same = await notice.elementHandle();
  put("far.js", text(3));
  await page.waitForTimeout(1500);
  assert.ok(await same.evaluate((el) => el.isConnected), "the notice came anew");
  await notice.getByRole("button", { name: "Reload" }).click();
  await notice.waitFor({ state: "detached" });
  await opens("v", ".secondPane");
  await second.filter({ hasText: "return 3" }).waitFor();
  await page.keyboard.press("q");
  // A new file, with a list open that stays.
  await opens("w", ".usagePanel");
  const trees = [];
  const listen = (r) => r.url().endsWith("/owner/file_tree") && trees.push(r.postDataJSON());
  page.on("request", listen);
  put("fresh.js", ["const needle = 1;"]);
  await notice.waitFor({ timeout: 12000 });
  // The explorer reads it when a person goes there, and asks for no index of it.
  assert.deepEqual(trees, []);
  await file("near.js").hover();
  await file("fresh.js").waitFor();
  assert.deepEqual([...new Set(trees.map((r) => r.navigation))], [false]);
  page.off("request", listen);
  await page.keyboard.press("Control+p");
  await page.getByRole("combobox", { name: "Find a file" }).fill("fresh");
  await page.locator(".finder [role=option]").filter({ hasText: "fresh.js" }).waitFor();
  assert.equal(await page.locator(".usagePanel").count(), 1);
  await page.keyboard.press("Enter");
  await page.locator('.code[aria-label="fresh.js"] .row').first().waitFor();
  await notice.waitFor({ state: "detached" });
  // A new text, with code marked.
  await file("near.js").click();
  await near.waitFor();
  await page.mouse.dblclick(...(await point(page, "far();", "far")));
  await page.mouse.move(0, 0);
  put("fresh.js", ["const thread = 1;"]);
  await notice.waitFor({ timeout: 12000 });
  await page.keyboard.press("Control+Shift+f");
  await page.getByLabel("Search in all files", { exact: true }).fill("thread");
  const match = (text) => page.locator(".results button").filter({ hasText: text }).first();
  await match("thread").waitFor();
  // Searching again finds what came since, and so does a page that goes on.
  const checked = () =>
    page.waitForResponse(
      async (r) => r.url().endsWith("/owner/explore") && !!(await r.json()).exploration_id,
      { timeout: 12000 },
    );
  put("fresh.js", ["const thread = 1;", "const second_thread = 2;"]);
  await checked();
  await checked();
  assert.equal(await match("second_thread").count(), 0, "the search ran by itself");
  await page.getByRole("button", { name: "All files", exact: true }).click();
  await match("second_thread").waitFor();
  // Its text is selected, and does not hold the page like marked code.
  await page.mouse.click(...(await moveToName(page, "far();", "far", "head")));
  await page.mouse.move(0, 0);
  put("fresh.js", ["const thread = 1;", "const third_thread = 3;"]);
  await match("third_thread").waitFor({ timeout: 12000 });
  // Its bar stays open, and does not close a list that is opened after it.
  await page.getByLabel("Search in all files", { exact: true }).fill("far();");
  await match("far();").click();
  await near.waitFor();
  await point(page, "far();", "far");
  await page.keyboard.press("w");
  const uses = page.locator(".usagePanel");
  await uses.waitFor();
  put("fresh.js", ["const last = 1;"]);
  await notice.waitFor({ timeout: 12000 });
  assert.equal(await uses.count(), 1, "the search closed the list");
  for (let i = 0; i < 3; i++) await page.keyboard.press("Escape");
  // The notice of a file goes with it, and the page goes on.
  await file("near.js").click();
  await near.waitFor();
  put("near.js", ['import { far } from "./far.js";', "far(2);", "far();"]);
  const own = page.locator(".banner").filter({ hasText: /^Changed on disk/ });
  await own.waitFor({ timeout: 12000 });
  await file("far.js").click();
  await own.waitFor({ state: "detached" });
  // The explorer stays where a person scrolled it when files come above.
  mkdirSync(join(dir, "many"));
  for (let i = 10; i < 90; i++) put(`many/${i}.js`, ["1;"]);
  await page.getByRole("treeitem", { name: "many" }).click({ timeout: 12000 });
  const tree = page.getByRole("tree");
  const { height } = await file("far.js").boundingBox();
  let top = 40.5 * height;
  await tree.evaluate((el, top) => {
    el.scrollTop = top;
  }, top);
  const middle = () => topOf(page, '.file[data-path="many/50.js"]');
  const there = await middle();
  const stays = async (rows = 1) => {
    top += rows * height;
    await page.waitForFunction(
      (top) => Math.abs(document.querySelector("[role=tree]").scrollTop - top) < 2,
      top,
      { timeout: 12000 },
    );
    assert.ok(Math.abs((await middle()) - there) < 2, "the explorer moved");
  };
  await page.mouse.move(0, 0);
  // It also comes above the chosen row, which is out of view.
  const chosen = async () => Number((await tree.getAttribute("aria-activedescendant")).slice(5));
  const was = await chosen();
  put("a.js", ["1;"]);
  await stays();
  assert.equal(await chosen(), was + 1);
  // Also while it is closed, for several versions.
  const heading = page.locator(".files .heading");
  await heading.click();
  for (const name of ["b.js", "c.js"]) {
    const listed = page.waitForResponse("**/owner/file_tree", { timeout: 12000 });
    put(name, ["1;"]);
    await (await listed).finished();
  }
  await page.locator(".files .late").waitFor({ state: "detached" });
  await heading.click();
  await stays(2);
  // The row at the top goes, and the one above it takes its place.
  const first = await tree.evaluate((el) => {
    const { top } = el.getBoundingClientRect();
    const rows = [...el.querySelectorAll(".file")];
    return rows.find((row) => row.getBoundingClientRect().bottom > top + 1).dataset.path;
  });
  rmSync(join(dir, first));
  await stays(-1);
  await page.locator(".code .row").filter({ hasText: "far()" }).waitFor();
  await point(page, "function far()", "far");
  await page.keyboard.press("w");
  await uses.waitFor();
  put("many/02.js", ["1;"]);
  await notice.waitFor({ timeout: 12000 });
  await tree.hover();
  await stays();
  await page.keyboard.press("Escape");
  await page.mouse.move(0, 0);
  await notice.waitFor({ state: "detached" });
  await readsSlowly(page, { dir, put, file, tree, stays });
  // Another file is shown there.
  await page.keyboard.press("Control+p");
  await page.getByRole("combobox", { name: "Find a file" }).fill("near.js");
  await page.keyboard.press("Enter");
  await near.first().waitFor();
  await file("near.js").waitFor();
  for (const name of [
    "a.js",
    "aaa.js",
    "b.js",
    "c.js",
    "far.js",
    "near.js",
    "fresh.js",
    "second.js",
    "text.js",
    "many",
  ])
    rmSync(join(dir, name), { recursive: true });
}

// The page goes on to a version with these rows by itself, or waits for Reload when
// they change what is on screen.
async function arrives(page, rows) {
  const button = page.getByRole("button", { name: "Reload", exact: true });
  await rows.or(button).first().waitFor({ state: "attached", timeout: 12000 });
  // It goes again when the file was only half written.
  if (!(await rows.count())) await button.click().catch(() => {});
  await rows.first().waitFor({ state: "attached" });
}
const edited = (lines, name) =>
  lines.map((line) => (line.startsWith(`const ${name} `) ? `${line} // edited` : line));

// The top of the one element with the text, found and measured in one step. A new version
// of the code builds its rows again, and one that was found before has no box then.
async function topOf(page, selector, text = "") {
  const found = await page.waitForFunction(
    ([selector, text]) => {
      const all = [...document.querySelectorAll(selector)].filter((el) =>
        el.textContent.includes(text),
      );
      return all.length === 1 && [all[0].getBoundingClientRect().y];
    },
    [selector, text],
  );
  return (await found.jsonValue())[0];
}

// Equal lines elsewhere in the file do not take the place of those on screen when one
// of them changes.
async function followsOnlyItsLines(page, { dir, put, some }) {
  const code = page.locator(".code");
  const button = page.getByRole("button", { name: "Reload", exact: true });
  const block = some("block", 1, 50);
  await page.locator('.file[data-path="tail.js"]').click();
  for (const [name, lines, line] of [
    ["twice.js", [...some("one", 1, 100), ...block, ...some("two", 1, 100), ...block], 106],
    ["equal.js", Array(300).fill('{ "count": 0 },'), 151],
    ["blank.js", [...some("one", 1, 60), ...Array(80).fill(""), ...some("two", 1, 60)], 80],
  ]) {
    put(name, lines);
    await page.locator(`.file[data-path="${name}"]`).click({ timeout: 12000 });
    const rows = `.code[aria-label="${name}"]`;
    const top = (line) => topOf(page, `${rows} .row[data-row="${line}"]`);
    await page.locator(`${rows} .source`).first().waitFor();
    // Only a few lines are in view, and all of them are in the part that is there twice.
    await code.evaluate((el, line) => {
      const height = parseFloat(getComputedStyle(el).lineHeight);
      el.style.maxHeight = `${20 * height}px`;
      el.scrollTop = (line - 1) * height;
    }, line);
    const y = await top(line - 1);
    put(name, lines.with(line + 9, "changed();"));
    await button.waitFor({ timeout: 12000 });
    assert.ok(Math.abs((await top(line - 1)) - y) < 1, `${name} moved`);
    // Back as it was, and changed elsewhere, it goes on.
    put(name, ["before();", ...lines]);
    await button.waitFor({ state: "detached", timeout: 12000 });
    const by = (await top(line)) - y;
    assert.ok(Math.abs(by) < 0.1, `${name} moved by ${by} px as it went on`);
  }
  // Only a very large repository gets a pause after a long look. Here the clock of the page
  // jumps during one, as on a busy machine, and the next ones come as before.
  const look = "**/owner/explore";
  let slowed = false;
  let large;
  const slow = async (route) => {
    const first = !slowed;
    slowed = true;
    if (first)
      await page.evaluate(() => {
        const now = performance.now.bind(performance);
        performance.now = () => now() + 20_000;
      });
    if (!first || !large) return route.continue().catch(() => {});
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...(await response.json()), large: true } });
    large.resolve();
  };
  await page.route(look, slow);
  await routesApply(page);
  // One can be under way before the route. The third comes after the long one.
  for (let i = 0; i < 3; i++) await page.waitForRequest(look, { timeout: 12000 });
  // In a very large one it would be a minute now. Who comes back to the window ends it.
  large = Promise.withResolvers();
  slowed = false;
  await large.promise;
  const again = page.waitForRequest(look).then(() => true);
  while (!(await Promise.race([again, page.waitForTimeout(50)])))
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.unroute(look, slow);
  await page.evaluate(() => delete performance.now);
  // At other lines the page looks again soon, however long it was to wait.
  await page.locator('.file[data-path="twice.js"]').click();
  const rows = page.locator('.code[aria-label="twice.js"] .row');
  await rows.first().waitFor();
  await code.evaluate((el) => el.scrollTo(0, 0));
  put("twice.js", [
    "changed();",
    ...some("one", 1, 100),
    ...block,
    ...some("two", 1, 100),
    ...block,
  ]);
  await button.waitFor({ timeout: 12000 });
  await page.evaluate(() => {
    const now = performance.now();
    performance.now = () => now;
  });
  await code.evaluate((el) => el.scrollTo(0, 60 * parseFloat(getComputedStyle(el).lineHeight)));
  await button.waitFor({ state: "detached", timeout: 12000 });
  await page.evaluate(() => delete performance.now);
  await code.evaluate((el) => {
    el.style.maxHeight = "";
  });
  await page.locator('.file[data-path="tail.js"]').click();
  for (const name of ["twice.js", "equal.js", "blank.js"]) rmSync(join(dir, name));
}

// What a reader opened, and where they are, while an agent goes on in the
// working tree.
async function liveTree(page, { dir, git, put, some, config }, phase) {
  const code = page.locator(".code");
  const row = (name) => code.locator(".row").filter({ hasText: `const ${name} =` });
  const y = (name) => topOf(page, ".code .row", `const ${name} =`);
  config("set", "viewer.refresh_ms=500", "review.after_check=stay");
  const id = await page.evaluate(async (repo) => {
    const { owner } = await import("/session.js");
    const reply = await owner("explore", { repo, at: "WORKTREE", compare: "HEAD" });
    return (await reply.json()).exploration_id;
  }, dir);
  await page.goto(new URL(`/#explore=${id}`, page.url()).href);
  await page.reload();
  // First, while nothing else changes.
  await keepsPanels(page, { put, some });
  await keepsOpened(page, { put, some, row, y });
  await followsOnlyItsLines(page, { dir, put, some });
  await page.locator('.file[data-path="runs.js"]').click();
  await setLayout(page, "New only");
  await code
    .locator(".removed")
    .filter({ hasText: /^−15$/ })
    .click({ position: { x: 4, y: 6 } });
  await row("old1").waitFor();
  await code.evaluate((el) => {
    el.scrollTop = 21 * parseFloat(getComputedStyle(el).lineHeight);
  });
  const names = ["old1", "keep30"];
  const before = await Promise.all(names.map(y));
  const holds = async (what) => {
    const now = await Promise.all(names.map(y));
    assert.ok(
      now.every((v, i) => Math.abs(v - before[i]) < 1),
      `${what}: ${now} and ${before}`,
    );
  };
  const button = page.getByRole("button", { name: "Reload", exact: true });
  const reload = (text) => arrives(page, code.locator(".row").filter({ hasText: text }));
  // A mark goes with the change that was read, and stays while others come.
  const read = page.locator('.file[data-path="runs.js"]').getByLabel("Read", { exact: true });
  await page.keyboard.press("x");
  await read.waitFor();
  put("other.js", some("other", 1, 1));
  await page.locator('.file[data-path="other.js"]').waitFor({ timeout: 12000 });
  await row("old2").waitFor();
  await holds("another file changed");
  await read.waitFor();
  // The toolbar goes after the branch, also when no file changes with it.
  const reading = page.getByRole("button", { name: "At", exact: true });
  for (const branch of ["topic", "main"]) {
    git("-C", dir, "switch", "-q", ...(branch === "topic" ? ["-c"] : []), branch);
    await reading.getByText(branch, { exact: true }).waitFor({ timeout: 12000 });
  }
  // The same block, further down in the file. The page waits for Reload while the
  // lines on screen are gone, and goes on by itself once they are there again.
  const kept = ["pick(0);", "function pick(n) { return n; }", ...some("keep", 1, 60)];
  put("runs.js", []);
  await button.waitFor({ timeout: 12000 });
  put("runs.js", [...some("more", 1, 3), ...kept]);
  const comes = (text) =>
    code.locator(".row").filter({ hasText: text }).waitFor({ state: "attached", timeout: 12000 });
  await comes("24const keep19");
  await button.waitFor({ state: "detached" });
  await row("old2").waitFor();
  await holds("lines added above");
  await read.waitFor({ state: "detached" });
  // Marked text keeps the page as it is.
  await row("keep21")
    .locator(".source")
    .click({ position: { x: 11, y: 5 } });
  await page.keyboard.press("Shift+ArrowDown");
  put("runs.js", [...some("more", 1, 5), ...kept]);
  await button.waitFor({ timeout: 12000 });
  await page.keyboard.press("Escape");
  await comes("26const keep19");
  await holds("text was marked");
  // The clicked line stays the one that *Comment* is for, whatever the mouse crosses.
  await row("keep21")
    .locator(".source")
    .click({ position: { x: 380, y: 5 } });
  put("runs.js", [...some("more", 1, 8), ...kept]);
  await comes("29const keep19");
  const comment = page.locator("footer button").filter({ hasText: "Comment" });
  const { x: left, y: foot } = await comment.boundingBox();
  await page.mouse.move(left + 5, foot + 5, { steps: 20 });
  await comment.click();
  await page.locator(".blurbTitle").filter({ hasText: "runs.js · head line 31" }).waitFor();
  await page.keyboard.press("Escape");
  // Also after a layout that does not show it.
  await row("keep30")
    .locator(".source")
    .click({ position: { x: 380, y: 5 } });
  await page.keyboard.press("z");
  await code.locator(".leftOut").first().waitFor();
  await page.keyboard.press("z");
  await row("keep30").and(page.locator(".active")).waitFor();
  await page.keyboard.press("c");
  await page.locator(".blurbTitle").filter({ hasText: "runs.js · head line 40" }).waitFor();
  await page.keyboard.press("Escape");
  await page.mouse.move(left + 5, foot + 5, { steps: 20 });
  await comment.click();
  await page.locator(".blurbTitle").filter({ hasText: "runs.js · head line 40" }).waitFor();
  await page.keyboard.press("Escape");
  // A line that the pointer went to since then is the marked one instead.
  await row("keep30")
    .locator(".source")
    .click({ position: { x: 380, y: 5 } });
  await page.keyboard.press("z");
  await code.locator(".leftOut").first().waitFor();
  await row("keep20").locator(".source").hover();
  await page.keyboard.press("z");
  await row("keep30").waitFor();
  await row("keep20").and(page.locator(".active")).waitFor();
  // A line of the block is back. Both parts of it stay open.
  put("runs.js", [...kept.slice(0, 21), ...some("old", 8, 8), ...kept.slice(21)]);
  await reload("22const old8");
  await holds("the block changed");
  // With the cursor out of view, an unchanged line at the top holds the place.
  const scroll = (rows) =>
    code.evaluate((el, rows) => {
      el.scrollTop = rows * parseFloat(getComputedStyle(el).lineHeight);
    }, rows);
  await scroll(41);
  await row("old1").waitFor({ state: "detached" });
  const still = await y("keep40");
  put("runs.js", [...some("more", 1, 9), ...kept]);
  await reload("51const keep40");
  assert.ok(Math.abs((await y("keep40")) - still) < 1, "an unchanged line at the top moved");
  // Also when `d` comes before the new rows do.
  const there = await y("keep40");
  put("runs.js", [...some("more", 1, 12), ...edited(kept, "keep44")]);
  await button.waitFor({ timeout: 12000 });
  const release = Promise.withResolvers();
  await page.route("**/owner/file_rows", async (route) => {
    await release.promise;
    await route.continue().catch(() => {});
  });
  await routesApply(page);
  const rows = page.waitForRequest("**/owner/file_rows");
  await button.click();
  await rows;
  await page.keyboard.press("d");
  release.resolve();
  await comparison(page).filter({ hasText: "HEAD" }).waitFor({ state: "detached" });
  await code.locator(".row").filter({ hasText: "54const keep40" }).waitFor();
  assert.ok(Math.abs((await y("keep40")) - there) < 1, "the place went by its line number");
  await page.unroute("**/owner/file_rows");
  await page.keyboard.press("d");
  await comparison(page).filter({ hasText: "HEAD" }).waitFor();
  // The place does not move bit by bit, and an added line keeps the cursor when
  // others are added between the top of the screen and it.
  const mine = [...kept.slice(0, 40), "const mine = 1;", ...kept.slice(40)];
  put("runs.js", mine);
  await reload("const mine");
  await code.evaluate((el) => {
    el.scrollTop = 25.4 * parseFloat(getComputedStyle(el).lineHeight);
  });
  await row("mine")
    .locator(".source")
    .click({ position: { x: 11, y: 5 } });
  const first = await y("keep26");
  for (let n = 1; n <= 4; n++) {
    put("runs.js", [...some("more", 1, n), ...mine]);
    await reload(`${29 + n - 1}const keep26`);
  }
  assert.ok(Math.abs((await y("keep26")) - first) < 0.7, `${await y("keep26")} from ${first}`);
  put("runs.js", [...mine.slice(0, 35), ...some("between", 1, 3), ...mine.slice(35)]);
  await reload("const between3");
  await code.locator(".row.active").filter({ hasText: "const mine" }).waitFor();
  // Edits of a long added block come above the cursor, below it or both. An
  // unchanged line can be in view on one side of it or on none.
  const [above, below] = [kept.slice(0, 22), kept.slice(22)];
  const at = (list, i, ...lines) => [...list.slice(0, i), ...lines, ...list.slice(i)];
  const swap = async (block) => {
    const old = await code.locator(".block").elementHandle();
    put("runs.js", [...above, ...block, ...below]);
    const came = old.waitForElementState("hidden", { timeout: 12000 });
    const waits = button.waitFor({ timeout: 12000 }).then(
      () => true,
      () => false,
    );
    if (await Promise.race([came, waits])) await button.click().catch(() => {});
    await came;
    await code.locator(".row").first().waitFor();
  };
  for (const [size, cursor, top] of [
    [30, 25, 12],
    [120, 60, 50],
  ]) {
    let block = some("own", 1, size);
    await swap(block);
    await code.evaluate((el, rows) => {
      el.scrollTop = rows * parseFloat(getComputedStyle(el).lineHeight);
    }, above.length + top);
    const own = code.locator(".row.active").filter({ hasText: `const own${cursor} ` });
    await row(`own${cursor}`)
      .locator(".source")
      .click({ position: { x: 11, y: 5 } });
    const where = () => topOf(page, ".code .row.active", `const own${cursor} `);
    const held = await where();
    const edits = [
      ["added at the start", (b) => [...some("a", 1, 5), ...b]],
      ["added after the fifth line", (b) => at(b, 5, ...some("b", 1, 5))],
      ["removed at the start", (b) => b.slice(5)],
      ["added at the end", (b) => [...b, ...some("c", 1, 5)]],
      ["added before the last two", (b) => at(b, b.length - 2, ...some("d", 1, 5))],
      ["removed at the end", (b) => b.slice(0, -5)],
      ["added and removed around it", (b) => [...some("e", 1, 4), ...b.slice(0, -3)]],
    ];
    // The longer block needs only every other one.
    for (const [what, edit] of edits.filter((_, i) => size === 30 || i % 2 === 0)) {
      block = edit(block);
      await swap(block);
      const number = above.length + 1 + block.findIndex((l) => l.startsWith(`const own${cursor} `));
      const text = `${number}+const own${cursor} `;
      await code.locator(".row").filter({ hasText: text }).waitFor();
      assert.equal(await own.count(), 1, `${size} lines, ${what}: the cursor left its line`);
      const now = await where();
      assert.ok(Math.abs(now - held) < 1, `${size} lines, ${what}: moved ${now - held} px`);
    }
  }
  put("runs.js", [...some("more", 1, 12), ...kept]);
  await reload("54const keep40");
  // The lines at the cursor and all before it are gone.
  await scroll(0);
  const name = { position: { x: 11, y: 5 } };
  await row("more2").locator(".source").click(name);
  put("runs.js", kept);
  await reload("22const keep20");
  // The cursor stays on the side it was put on.
  await setLayout(page, "Split");
  await page.locator(".code.split").waitFor();
  await scroll(40);
  await row("keep40").locator("[data-side=base] .source").click(name);
  put("runs.js", [...some("more", 1, 2), ...kept]);
  await reload("const keep40 = pick(40);44const keep40");
  await code.locator(".row.active[data-active=base]").filter({ hasText: "keep40" }).waitFor();
  await page.keyboard.press("c");
  await page.locator(".blurbTitle").filter({ hasText: "runs.js · base line 59" }).waitFor();
  await page.keyboard.press("Escape");
  // Also when the end of the file is gone, and with it the line.
  await scroll(60);
  await row("keep55").locator("[data-side=head] .source").click(name);
  put("runs.js", kept.slice(0, 12));
  await reload("const keep10 = pick(10);12const keep10");
  await code.locator(".row.active[data-active=head]").waitFor();
  await page.keyboard.press("c");
  await page.locator(".blurbTitle").filter({ hasText: "runs.js · head line 12" }).waitFor();
  await page.keyboard.press("Escape");

  // Reload says that it works, once. What is opened meanwhile stops it, and
  // all of the typing goes there.
  put("runs.js", edited(kept, "keep10"));
  await button.waitFor({ timeout: 12000 });
  const held = [];
  // The page goes on looking by itself meanwhile.
  const reloads = (request) =>
    request.url().endsWith("/owner/explore") && !request.postDataJSON().watching;
  const hold = (route) => (reloads(route.request()) ? held.push(route) : route.continue());
  await page.route("**/owner/explore", hold);
  await routesApply(page);
  const asked = page.waitForRequest(reloads);
  await button.click();
  await asked;
  const works = page.getByRole("button", { name: "Reloading…", exact: true });
  await works.click({ force: true });
  // A layout does not wait for it.
  for (const state of ["detached", "attached"]) {
    await page.keyboard.press("s");
    await page.locator(".code.split").waitFor({ state });
  }
  // `d` waits for it, and goes with it.
  const against = (name) => comparison(page).filter({ hasText: name });
  await page.keyboard.press("d");
  await against("HEAD").waitFor({ state: "detached" });
  await row("keep5").locator("[data-side=head] .source").click(name);
  await page.keyboard.press("c");
  await page.keyboard.type("Is this");
  await button.waitFor();
  await against("HEAD").waitFor();
  assert.equal(held.length, 1, "a second click asked again");
  const answer = page.waitForResponse((response) => reloads(response.request()));
  await held[0].continue();
  await (await answer).finished();
  await page.unroute("**/owner/explore", hold);
  await page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
  );
  await page.keyboard.type(" still used?");
  const field = page.locator(".blurb textarea");
  assert.equal(await field.inputValue(), "Is this still used?");
  await page.keyboard.press("Escape");
  const titled = (text) => page.locator(".blurbTitle").filter({ hasText: text }).waitFor();
  const write = async (line) => {
    await row(line).locator("[data-side=head] .source").click(name);
    await page.keyboard.press("Escape");
    await page.keyboard.press("c");
  };
  const keysWork = async () => {
    for (const name of ["None", "HEAD"]) {
      await page.keyboard.press("d");
      await against(name).waitFor();
    }
  };
  await keysWork();
  // A comparison takes its place too, also one that cannot be opened.
  const late = Promise.withResolvers();
  await page.route("**/owner/explore", async (route) => {
    const { refresh, watching } = route.request().postDataJSON();
    if (refresh && !watching) await late.promise;
    await route.continue().catch(() => {});
  });
  await routesApply(page);
  await button.click();
  await works.waitFor();
  await page.getByRole("button", { name: "Compare with", exact: true }).click();
  const picker = page.getByLabel("Search branches, tags or commits");
  await picker.fill("no-such-branch");
  await picker.press("Enter");
  await page.locator(".messages").getByText("no-such-branch").waitFor();
  await button.waitFor();
  late.resolve();
  await page.unroute("**/owner/explore");
  await page.locator(".messages").getByLabel("Dismiss").first().click();
  await reload("const keep12 = pick(12);14const keep12");
  // The draft that stopped the Reload is still on its code after another one.
  await code.locator(".marker.draft").waitFor();
  await write("keep5");
  await titled("runs.js · head line 7");
  assert.equal(await field.inputValue(), "Is this still used?");
  await page.keyboard.press("Escape");
  // The change is gone again, which also ends the notice without Reload.
  put("runs.js", edited(kept, "keep5"));
  await button.waitFor({ timeout: 12000 });
  put("runs.js", edited(kept, "keep10"));
  await button.waitFor({ state: "detached", timeout: 12000 });
  await works.waitFor({ state: "detached" });
  await keysWork();
  // Reload closes the box. The draft is on the same code further down. A box
  // opened before the answer stays as it is.
  put("runs.js", [...some("more", 1, 2), ...kept]);
  await button.waitFor({ timeout: 12000 });
  await write("keep5");
  const answers = Promise.withResolvers();
  await page.route("**/owner/place_drafts", async (route) => {
    await answers.promise;
    // One that was replaced is gone.
    await route.continue().catch(() => {});
  });
  await reload("const keep12 = pick(12);16const keep12");
  await write("keep5");
  await titled("runs.js · head line 9");
  assert.equal(await field.inputValue(), "");
  answers.resolve();
  await code.locator(".marker.draft").waitFor();
  assert.equal(await field.inputValue(), "");
  await page.unroute("**/owner/place_drafts");
  await page.keyboard.press("Escape");
  await write("keep5");
  await titled("runs.js · head line 9");
  assert.equal(await field.inputValue(), "Is this still used?");
  await field.fill("");
  await page.keyboard.press("Escape");
  // Without its code it is in Comments, and not on the line with its number.
  await write("more2");
  await field.fill("Why two?");
  await page.keyboard.press("Escape");
  put("runs.js", ["changed(1);", "changed(2);", ...kept]);
  await button.waitFor({ timeout: 12000 });
  await button.click();
  const lost = page.locator(".feedbackButton").filter({ hasText: "1 outdated draft" });
  await lost.waitFor();
  assert.equal(await code.locator(".marker.draft").count(), 0);
  await lost.click();
  await page.locator(".feedbackRows button").filter({ hasText: "Why two?" }).click();
  await page.locator(".blurb .threadState").getByText("Outdated").waitFor();
  assert.equal(await field.inputValue(), "Why two?");
  await page.getByRole("button", { name: "Open original", exact: true }).click();
  await row("more2").waitFor();
  await titled("runs.js · head line 2");
  // Discarded, it does not come back.
  await field.fill("");
  await page.keyboard.press("Escape");
  await page.goBack();
  await code.locator(".row").filter({ hasText: "changed(2);" }).waitFor();
  await lost.waitFor({ state: "detached" });
  phase("client newer versions");
  await keepsReading(page, (n) => put("other.js", some("other", n, n)));
  await tellsOfNewer(page, { dir, put });
  put("runs.js", kept);
  config("unset", "viewer.refresh_ms");
  config("unset", "review.after_check");
  for (const name of ["other.js", "z.js", "latest.js"]) unlinkSync(join(dir, name));
}

// A new version that nobody asked for closes nothing.
async function keepsPanels(page, { put, some }) {
  await page.locator(".code .source").first().waitFor();
  const [found, answer] = [Promise.withResolvers(), Promise.withResolvers()];
  const hold = async (route) => {
    const response = await route.fetch();
    if (!(await response.json()).unchanged) {
      found.resolve();
      await answer.promise;
    }
    await route.fulfill({ response });
  };
  await page.route("**/owner/explore", hold);
  put("z.js", some("later", 1, 2));
  await found.promise;
  await page.keyboard.press("Control+p");
  const finder = page.getByRole("combobox", { name: "Find a file" });
  const option = (name) => page.locator(".finder .option").filter({ hasText: name });
  await finder.fill("js");
  await option("only.js").waitFor();
  const chosen = page.locator(".finder .chosen");
  const name = await chosen.getAttribute("title");
  const files = Promise.withResolvers();
  await page.route("**/owner/file_tree", async (route) => {
    if (route.request().postDataJSON().names) await files.promise;
    await route.continue();
  });
  answer.resolve();
  await page.locator(".lookup .hint").filter({ hasText: "An older version" }).waitFor();
  // Enter waits for the new list, and then opens the file that was highlighted,
  // although the new file comes above it.
  await finder.press("Enter");
  assert.equal(await chosen.getAttribute("title"), name);
  files.resolve();
  await finder.waitFor({ state: "detached" });
  await page.locator(`.code[aria-label="${name}"] .source`).first().waitFor();
  await page.unroute("**/owner/file_tree");
  await page.keyboard.press("Control+p");
  await finder.fill("js");
  await option("only.js").waitFor();
  assert.equal(await chosen.getAttribute("title"), "z.js");
  await finder.fill("z.js");
  await option("z.js").click();
  await page.unroute("**/owner/explore", hold);
  await page.locator('.code[aria-label="z.js"] .source').first().waitFor();
  const indexes = page.locator(".indexes");
  await page.locator(".indexSource").click();
  await indexes.waitFor();
  // Nor does it take the focus from the search that a person types in.
  await page.locator(".code").focus();
  await page.keyboard.press("Control+f");
  const search = page.getByRole("textbox", { name: "Search in the file" });
  await search.fill("lat");
  put("latest.js", some("latest", 1, 1));
  await page.locator('.file[data-path="latest.js"]').waitFor({ timeout: 12000 });
  assert.equal(await indexes.count(), 1);
  await page.keyboard.type("er");
  assert.equal(await search.inputValue(), "later");
  await search.press("Escape");
  await page.locator(".indexSource").click();
  await indexes.waitFor({ state: "detached" });
}

// Lines that were opened in Changes only stay so when a change splits them, and come
// back with the place. The reader's line does not move.
async function keepsOpened(page, { put, some, row, y }) {
  const open = (name) => page.locator(`.file[data-path="${name}"]`).click();
  await open("long.js");
  await row("keep1").waitFor();
  await setLayout(page, "Changes only");
  await page
    .locator(".leftOut")
    .first()
    .click({ position: { x: 60, y: 8 } });
  await row("keep1").waitFor();
  await page.locator(".code").evaluate((el) => {
    el.scrollTop = 195 * parseFloat(getComputedStyle(el).lineHeight);
  });
  await row("keep200").locator(".source").last().click();
  const before = await y("keep200");
  const holds = async (what) => {
    await row("keep200").waitFor();
    const now = await y("keep200");
    assert.ok(Math.abs(now - before) < 1, `${what}: ${now} and ${before}`);
  };
  const lines = some("keep", 1, 600);
  put("long.js", [...lines.slice(0, 187), "changed();", ...lines.slice(188)]);
  await arrives(page, page.locator(".row").filter({ hasText: "changed();" }));
  await holds("a change in the opened lines");
  // Lines that are deleted there were not opened as removed ones.
  await setLayout(page, "New only");
  put("long.js", [
    ...lines.slice(0, 187),
    "changed();",
    ...lines.slice(188, 210),
    ...lines.slice(220),
  ]);
  await arrives(page, page.locator(".removed").filter({ hasText: /^−10$/ }));
  await row("keep210").waitFor();
  assert.equal(await row("keep215").count(), 0, "deleted lines are shown");
  await setLayout(page, "Unified");
  await holds("New only and back");
  await open("tail.js");
  await page.locator('.code[aria-label="tail.js"] .source').first().waitFor();
  await page.goBack();
  // The other file has a line of that name too.
  await page.locator('.code[aria-label="long.js"] .source').first().waitFor();
  await holds("Back");
  await setLayout(page, "Whole file");
  put("long.js", lines);
}

// The row for the lines that Changes only leaves out: a click and the key show them
// below it and fold them, and it says what is hidden there.
async function linesLeftOut(page, { code, row, y, near, shown, gone, press }) {
  await press("z");
  await gone("keep30");
  const left = code.locator(".leftOut").filter({ hasText: /^35 unchanged lines$/ });
  const [top, { y: at, height }] = [await y("keep22"), await left.boundingBox()];
  const toggle = async (act) => {
    await act();
    await shown("keep23");
    near(await y("keep22"), top, "line above the row");
    near(await y("keep23"), at + height, "first line below it");
    await act();
    await gone("keep23");
    near(await y("keep58"), at + height, "folded");
  };
  await toggle(() => left.click({ position: { x: 60, y: 8 } }));
  // The line below it has the key. The arrows go past the row.
  await row("keep58").locator(".source").click();
  await toggle(() => press("Shift+U"));
  await press("ArrowUp");
  await code.locator(".row.active").filter({ hasText: "const keep22 =" }).waitFor();
  // A draft on one of the lines is on the row.
  const draft = page.locator(".blurb textarea");
  const write = async (text) => {
    await press("z");
    await row("keep30").locator(".source").click();
    await press("Escape");
    await press("c");
    await draft.fill(text);
    await press("Escape");
    await draft.waitFor({ state: "detached" });
    await press("z");
    await gone("keep30");
  };
  await write("Why?");
  await code.locator(".leftOut[data-comments='1 comment']").waitFor();
  await write("");
  await code.locator(".leftOut[data-comments]").waitFor({ state: "detached" });
  // Find goes to a match there, and shows the lines around it.
  await press("Control+f");
  const find = page.locator(".findBar input").first();
  const goes = (name) =>
    code
      .locator(".row.active")
      .filter({ hasText: `const ${name} =` })
      .waitFor();
  // Enter counts before the matches are there, and while another layout loads.
  const held = async (url, act) => {
    const gate = Promise.withResolvers();
    const hold = async (route) => {
      await gate.promise;
      await route.continue();
    };
    await page.route(url, hold);
    await routesApply(page);
    const asked = page.waitForRequest(url);
    await act();
    await asked;
    await find.press("Enter");
    gate.resolve();
  };
  await held("**/owner/search", () => find.fill("keep40 ="));
  await goes("keep40");
  await page.unroute("**/owner/search");
  await find.fill("keep25 =");
  await page.locator(".findBar").getByText("0 / 1", { exact: true }).waitFor();
  await held("**/owner/file_rows", () => setLayout(page, "Changes only"));
  await goes("keep25");
  await page.unroute("**/owner/file_rows");
  assert.ok((await y("keep25")) - (await code.boundingBox()).y > 3 * height, "lines above it");
  await press("Escape");
  await press("Escape");
  await page.locator(".findBar").waitFor({ state: "detached" });
  await code.locator(".leftOut.open").click({ position: { x: 60, y: 8 } });
  await setLayout(page, "Whole file");
  await shown("keep30");
  await press("Home");
}

// The marks in New only for removed lines: the card, opening and folding by
// pointer and keyboard, and the open lines as ordinary code.
export async function removedLines(page, { dir, git, agent, config, copied }, phase) {
  const put = (name, lines) =>
    writeFileSync(join(dir, name), lines.map((line) => `${line}\n`).join(""));
  const some = (name, from, to) =>
    Array.from(
      { length: to - from + 1 },
      (_, i) => `const ${name}${from + i} = pick(${from + i});`,
    );
  const pick = "function pick(n) { return n; }";
  mkdirSync(dir);
  const before = [
    ...some("start", 1, 2),
    "pick(0);",
    pick,
    ...some("keep", 1, 19),
    ...some("old", 1, 15),
    ...some("keep", 20, 60),
    ...some("end", 1, 1),
  ];
  put("runs.js", before);
  put("emptied.js", some("empty", 1, 2));
  put("pairs.js", [...some("was", 1, 4), ...some("now", 9, 9)]);
  put("long.js", [...some("keep", 1, 380), ...some("old", 1, 10), ...some("keep", 381, 600)]);
  put("tail.js", [...some("keep", 1, 200), ...some("cut", 1, 20)]);
  put("only.js", [...some("cut", 1, 2), "keep();", ...some("cut", 3, 3)]);
  const wide = `const wide1 = "${"wide ".repeat(90)}";`;
  put("wide.js", [...some("keep", 1, 3), wide, ...some("keep", 4, 60)]);
  git("-C", dir, "init", "-q", "-b", "main");
  git("-C", dir, "add", ".");
  git("-C", dir, "commit", "-qm", "Before");
  put("runs.js", ["pick(0);", pick, ...some("keep", 1, 60)]);
  put("emptied.js", []);
  put("pairs.js", [...some("now", 1, 3), ...some("now", 9, 9)]);
  put("long.js", some("keep", 1, 600));
  put("tail.js", some("keep", 1, 200));
  put("only.js", ["keep();"]);
  put("wide.js", some("keep", 1, 60));
  const review = agent("submit", {
    repo: dir,
    head: "WORKTREE",
    base: "HEAD",
    mode: "non_blocking",
    items: [{ path: "runs.js" }],
  });

  const code = page.locator(".code");
  const press = (key) => page.keyboard.press(key);
  const button = (name) => page.getByRole("button", { name, exact: true });
  const row = (name) => code.locator(".row").filter({ hasText: `const ${name} =` });
  const mark = (count) => code.locator(".removed").filter({ hasText: new RegExp(`^−${count}$`) });
  // The count itself. The rule beside it runs under an open list.
  const count = (n) => mark(n).click({ position: { x: 4, y: 6 } });
  const y = (name) => topOf(page, ".code .row", `const ${name} =`);
  const near = (a, b, what) => assert.ok(Math.abs(a - b) < 1, `${what}: ${a} and ${b}`);
  const shown = (name) => row(name).waitFor();
  const gone = (name) => row(name).waitFor({ state: "detached" });
  await page.goto(review.url);
  await shown("keep1");
  await setLayout(page, "New only");
  await gone("old1");
  const wrapped = await code.evaluate((el) => el.classList.contains("wrap"));

  // The card lists the first lines and counts the rest.
  const card = page.locator(".removedCard");
  await mark(15).hover();
  await card.waitFor();
  assert.equal(await card.locator(".base").count(), 12);
  assert.equal(await card.locator(".number").first().textContent(), "24");
  assert.match(await card.locator(".hint").textContent(), /^3 more/);
  await row("keep10").locator(".source").hover();
  await card.waitFor({ state: "detached" });
  // It goes with its line when the code moves under a still pointer.
  await mark(15).hover();
  await card.waitFor();
  await code.evaluate((el) => {
    el.scrollTop = 3;
  });
  await card.waitFor({ state: "detached" });
  await press("Home");
  await row("keep10").locator(".source").hover();
  await mark(15).hover();
  await card.waitFor();
  await press("Escape");
  await card.waitFor({ state: "detached" });

  // Answers that arrive late show nothing.
  const opens = (request) =>
    request.url().endsWith("/owner/file_rows") && request.postDataJSON().expanded;
  const held = [];
  const hold = (route) => (opens(route.request()) ? held.push(route) : route.continue());
  async function ask(act) {
    const asked = page.waitForRequest(opens);
    await act();
    await asked;
  }
  // Answer a held request, and let the page paint what came of it.
  async function answer(route) {
    await page.evaluate(() => performance.clearResourceTimings());
    await route.continue();
    await page.waitForFunction(() =>
      performance.getEntriesByType("resource").some((e) => e.name.endsWith("/owner/file_rows")),
    );
    await page.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
    );
  }
  async function late(act, leave) {
    await ask(act);
    await leave();
    for (const route of held.splice(0)) await answer(route);
  }
  await row("keep10").locator(".source").hover();
  await page.route("**/owner/file_rows", hold);
  await routesApply(page);
  await late(
    () => mark(15).hover(),
    () => row("keep10").locator(".source").hover(),
  );
  assert.equal(await card.count(), 0);
  // Nor after a scroll that leaves the pointer on the same mark.
  await late(
    () => mark(15).hover(),
    () =>
      code.evaluate(async (el) => {
        const scrolled = new Promise((done) => el.addEventListener("scroll", done, { once: true }));
        el.scrollTop = 2;
        await scrolled;
      }),
  );
  assert.equal(await card.count(), 0);
  await press("Home");
  const show = button("Show 2 removed lines");
  await late(
    () => mark(15).click(),
    async () => {
      await page.locator('.file[data-path="emptied.js"]').click();
      await show.evaluate((el) => {
        window.offered = el;
      });
    },
  );
  assert.ok(await page.evaluate(() => window.offered.isConnected));
  await page.locator('.file[data-path="runs.js"]').click();
  await shown("keep1");
  // Quick clicks all count, whichever answer comes first.
  await ask(() => mark(2).click());
  await ask(() => mark(15).click());
  for (const route of held.splice(0).reverse()) await answer(route);
  await shown("start1");
  await shown("old1");
  await page.unroute("**/owner/file_rows", hold);
  await mark(15).click();
  await gone("old1");
  await mark(2).click();
  await gone("start1");

  // Open and fold with clicks at one spot, in each way of reading the file.
  async function toggle(what) {
    const [above, below] = [await y("keep19"), await y("keep20")];
    const box = await mark(15).boundingBox();
    const click = () => page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
    await click();
    await shown("old1");
    near(await y("keep19"), above, `${what}, line above the open lines`);
    near(await y("old1"), below, `${what}, first open line`);
    assert.equal(await row("old1").locator(".base .number").textContent(), "24");
    await click();
    await gone("old1");
    near(await y("keep20"), below, `${what}, folded`);
  }
  await toggle("whole file");
  await press("y");
  await page.waitForFunction(
    (was) => document.querySelector(".code").classList.contains("wrap") !== was,
    wrapped,
  );
  await toggle("other wrap");
  await page.evaluate(() => {
    document.documentElement.dataset.hide = "added_sign deleted_sign";
  });
  await setLayout(page, "Changes only");
  await gone("keep10");
  await toggle("changes only, signs off");
  await page.evaluate(() => {
    document.documentElement.dataset.hide = "";
  });
  await setLayout(page, "Whole file");
  await shown("keep10");

  // A name just under the rule keeps its own click.
  const name = await row("keep20").locator(".source").boundingBox();
  const letter = await row("keep20").evaluate((el) => {
    const range = document.createRange();
    range.selectNodeContents(el.querySelector(".source"));
    return range.getBoundingClientRect().width / el.querySelector(".source").textContent.length;
  });
  await page.mouse.click(name.x + 10 + 8 * letter, name.y + name.height / 3);
  await page.waitForFunction(
    () => String(CSS.highlights.get("selection")?.values().next().value) === "keep20",
  );
  assert.equal(await row("old1").count(), 0);

  // A list open at a name below the rule moves with the name.
  await press("w");
  const list = page.locator(".usagePanel");
  await list.waitFor();
  const aimed = () =>
    page.waitForFunction(() => {
      const panel = document.querySelector(".usagePanel");
      const line = [...document.querySelectorAll(".code .row")]
        .find((el) => el.textContent.includes("const keep20 ="))
        ?.getBoundingClientRect();
      if (panel.dataset.arrow !== "left" || !line) return;
      const tip =
        panel.getBoundingClientRect().top + parseFloat(panel.style.getPropertyValue("--tip"));
      return tip > line.top && tip < line.bottom;
    });
  await aimed();
  await count(15);
  await shown("old1");
  await aimed();
  await press("Escape");
  await list.waitFor({ state: "detached" });

  // A list keeps its distance from its line, and what it shows, also when
  // the open lines push its name out of view.
  async function uses(name) {
    const at = [...`const ${name} = p`].length;
    await row(name)
      .locator(".source")
      .hover({ position: { x: 10 + at * letter, y: 8 } });
    await press("w");
    await list.locator(".results button").first().waitFor();
    await list.locator(".results").evaluate((el) => {
      el.scrollTop = 60;
    });
  }
  async function stays(name, act) {
    const at = async () => {
      await page.evaluate(
        () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
      );
      const box = await list.boundingBox();
      const top = await list.locator(".results").evaluate((el) => el.scrollTop);
      return [box.x, box.y - (await y(name)), box.height, top];
    };
    const before = await at();
    await act();
    const after = await at();
    assert.ok(
      after.every((v, i) => Math.abs(v - before[i]) < 1),
      JSON.stringify({ before, after }),
    );
  }
  await count(15);
  await gone("old1");
  await uses("keep30");
  await stays("keep20", async () => {
    await count(15);
    await shown("old1");
  });
  // Another layout moves the name sideways, and the list with it.
  const beside = async () =>
    (await list.boundingBox()).x - (await row("keep30").locator(".source").boundingBox()).x;
  const gap = await beside();
  for (const [layout, numbers] of [
    ["Unified", 2],
    ["New only", 1],
  ]) {
    await setLayout(page, layout);
    // The new rows are there when they have as many columns of numbers.
    await page.waitForFunction((numbers) => {
      const row = document.querySelector(".code:not(.split) .row");
      return row?.querySelectorAll(".number").length === numbers;
    }, numbers);
    await frames(page);
    assert.ok(Math.abs((await beside()) - gap) < 1, `${layout}: not beside its name`);
  }
  await press("Escape");
  await list.waitFor({ state: "detached" });
  // One that is scrolled away stays away in another layout, also after removed
  // lines were folded and opened below it.
  await press("Home");
  await uses("keep1");
  await count(15);
  await gone("old1");
  await count(15);
  await shown("old1");
  const staysAway = async (what) => {
    await code.locator(".base .source").first().waitFor();
    // It has its place in the new layout once it has left the one at its name.
    await list.and(page.locator(":not(.attached)")).waitFor({ state: "attached" });
    assert.equal(await list.isVisible(), false, what);
    await setLayout(page, "New only");
    await shown("keep60");
    await press("Home");
  };
  await press("End");
  await shown("keep60");
  await setLayout(page, "Split");
  await staysAway("after a scroll");
  // Also when the key comes before anything has told of the scroll.
  await list.waitFor();
  await code.evaluate((el) => {
    el.focus();
    el.scrollTop = el.scrollHeight;
    el.dispatchEvent(new KeyboardEvent("keydown", { key: "s", code: "KeyS", bubbles: true }));
  });
  await staysAway("with a key right after a scroll");
  // One that is in view comes along, though its name is not.
  await list.waitFor();
  await code.evaluate(
    (el, by) => el.scrollBy(0, by),
    await list.evaluate((el) => {
      const pane = el.closest(".code").getBoundingClientRect();
      return el.getBoundingClientRect().bottom - pane.top - 60;
    }),
  );
  await setLayout(page, "Split");
  await code.locator(".base .source").first().waitFor();
  await list.and(page.locator(":not(.attached)")).waitFor();
  await setLayout(page, "New only");
  await page.locator(".code:not(.split) .source").first().waitFor();
  await press("Home");
  await press("Escape");
  await list.waitFor({ state: "detached" });
  // A list at an old name goes when its line folds, and comes back with it.
  await uses("old5");
  await stays("old5", async () => {
    await count(15);
    await list.waitFor({ state: "hidden" });
    await count(15);
    await list.waitFor();
  });
  await press("Escape");
  await list.waitFor({ state: "detached" });

  // Pointing at an open mark asks for no card.
  await row("keep10").locator(".source").hover();
  await page.evaluate(() => {
    const set = window.setTimeout;
    window.setTimeout = (run, delay) =>
      set(() => {
        run();
        if (delay !== 120) return;
        window.setTimeout = set;
        window.pointed = true;
      }, delay);
  });
  let previews = 0;
  const preview = (request) => opens(request) && previews++;
  page.on("request", preview);
  await mark(15).hover();
  await page.waitForFunction(() => window.pointed);
  page.off("request", preview);
  assert.equal(previews, 0);

  // What is open stays open in other layouts and while scrolling.
  await setLayout(page, "Split");
  await code.locator(".base .source").first().waitFor();
  await setLayout(page, "New only");
  await shown("old1");
  await press("End");
  await shown("keep60");
  await press("Home");
  await shown("old1");

  // Find leaves Changes only for the whole file, and the code stands still.
  await press("z");
  await gone("keep30");
  const context = code.locator(".row").filter({ hasText: /const keep\d+ =/ });
  const first = (await context.first().textContent()).match(/keep\d+/)[0];
  const still = await y(first);
  await press("Control+f");
  await shown("keep30");
  near(await y(first), still, "Find opened from Changes only");
  await press("Escape");
  await page.locator(".findBar").waitFor({ state: "detached" });
  near(await y(first), still, "Find closed");
  await linesLeftOut(page, { code, row, y, near, shown, gone, press });

  // Open lines are code: copy, find and comment.
  await row("old2")
    .locator(".source")
    .click({ position: { x: 11, y: 5 } });
  await press("Shift+ArrowDown");
  await copied("const old2 = pick(2);\nconst old3 = pick(3);\n");
  // The first Find in a file takes room above the code, and moves nothing.
  await code.evaluate((el) => {
    el.scrollTop = 200;
    window.block = el.querySelector(".block");
  });
  const read = await y("keep30");
  await press("Control+f");
  await page.locator(".findBar").waitFor();
  near(await y("keep30"), read, "Find opened");
  assert.ok(await page.evaluate(() => window.block.isConnected), "Find opened the file again");
  // One match in new lines, one in open lines and one in folded lines.
  await page.getByLabel("Search in the file").fill("(2);");
  await page
    .locator(".findBar")
    .getByText(/^\d \/ 2$/)
    .waitFor();
  await press("Escape");
  // The selection from before Find is still there.
  await copied("const old2 = pick(2);\nconst old3 = pick(3);\n");
  await press("Escape");
  await row("old3").locator(".source").hover();
  await press("c");
  await page.locator(".blurbTitle").filter({ hasText: "base line 26" }).waitFor();
  const field = page.locator(".blurb textarea");
  await field.fill("Why did this go?");
  await field.press("Control+Enter");
  await field.waitFor({ state: "detached" });
  await row("old3").locator(".marker.comment").waitFor();

  // A reference copied from the second pane, of an old name, has its text too.
  const old = row("old4").locator(".source");
  await old.hover({ position: { x: 10 + 14 * letter, y: 8 } });
  await press("v");
  await page.locator(".secondPane[data-side=base] .source").filter({ hasText: pick }).hover();
  const commit = git("-C", dir, "rev-parse", "HEAD");
  config("set", "viewer.reference_format=with_text");
  await copied(`${join(dir, "runs.js")}:4 @ ${commit}\n${pick}`, "l");
  config("unset", "viewer.reference_format");
  await press("q");
  await page.locator(".secondPane").waitFor({ state: "detached" });

  // Folding from inside a run that starts above the screen puts the next
  // line where the reader was.
  await code.evaluate((el) => {
    const line = parseFloat(getComputedStyle(el).lineHeight);
    el.scrollTop = 24 * line;
  });
  await row("old8").locator(".source").click();
  const inside = await y("old8");
  await press("Shift+U");
  await gone("old8");
  near(await y("keep20"), inside, "folded from inside");
  // The count, its card and the scroll bar say that a comment is in there.
  const holds = code.locator('.row[aria-description="1 comment on the removed lines"] .removed');
  await holds.waitFor();
  assert.equal(await holds.textContent(), "−15");
  assert.equal(await code.locator(".removed[data-comments]").count(), 1);
  assert.equal(await code.locator(".marker").count(), 0);
  await holds.hover();
  assert.match(await card.locator(".hint").textContent(), /^1 comment · 3 more/);
  await page.locator(".threadMarks .marker").click();
  const about = (text) => page.locator(".blurbTitle").filter({ hasText: text }).waitFor();
  await about("base line 26");
  await button("Resolve").click();
  await code.locator(".removed.resolved[data-comments]").waitFor();
  await field.press("Escape");
  // The scroll bar leads to the line with the count, where a new comment can start.
  await press("c");
  await about("head line 22");
  await field.press("Escape");
  await field.waitFor({ state: "detached" });
  // The key opens what is counted on the line.
  const thread = async () => {
    await page.locator(".commandsButton").click();
    await page.getByLabel("Find a command").fill("Open thread");
    await press("Enter");
  };
  await thread();
  await about("base line 26");
  await field.press("Escape");
  // The places of all marks take one request, which is made again a few times.
  let located = 0;
  let failing = 1;
  let unanswered = false;
  await page.route("**/owner/file_rows", (route) => {
    if (!route.request().postDataJSON().locate) return route.continue();
    located++;
    if (unanswered) {
      unanswered = false;
      return;
    }
    return failing-- > 0 ? route.abort() : route.continue();
  });
  const reopen = async () => {
    await setLayout(page, "Unified");
    await shown("old15");
    await setLayout(page, "New only");
    await gone("old15");
  };
  await reopen();
  await holds.waitFor();
  assert.equal(located, 2);
  failing = Infinity;
  await reopen();
  await page.locator(".messages").getByText("Failed to fetch").waitFor();
  assert.equal(located, 6);
  assert.equal(await holds.count(), 0);
  await page.locator(".messages").getByLabel("Dismiss").first().click();
  failing = 0;
  const note = { path: "runs.js", side: "base", lines: [2, 2], quote: "start2", body: "Unused" };
  const notes = { review_id: review.review_id, set: "Old", notes: [note] };
  agent("annotate", notes);
  await press("Home");
  await code.locator('.removed.before[data-comments="1 note"]').waitFor();
  await holds.waitFor();
  assert.equal(located, 7);
  const clear = async () => {
    agent("annotate", { ...notes, notes: undefined, clear: true });
    await code.locator('[data-comments="1 note"]').waitFor({ state: "detached" });
  };
  await clear();
  // One that is not answered does not hold up a later mark.
  unanswered = true;
  const sent = page.waitForRequest(
    (request) => request.url().endsWith("/owner/file_rows") && request.postDataJSON().locate,
  );
  await reopen();
  await sent;
  agent("annotate", notes);
  await code.locator('.removed.before[data-comments="1 note"]').waitFor();
  assert.equal(await holds.count(), 0);
  await clear();
  await page.unroute("**/owner/file_rows");
  await reopen();
  await holds.waitFor();

  // The keyboard reaches the same action, and stays on the mark.
  await press("Home");
  const line = await y("keep19");
  const active = (name) => code.locator(".row.active").filter({ hasText: `const ${name} =` });
  await row("keep20").locator(".source").click();
  assert.match(await row("keep20").getAttribute("aria-label"), /15 lines removed.*Shift-u to show/);
  await page.mouse.move(0, 0);
  await press("Shift+U");
  await active("old1").waitFor();
  near(await y("keep19"), line, "opened with a key");
  assert.match(await row("old1").getAttribute("aria-label"), /Shift-u to fold/);
  await press("Shift+U");
  await active("keep20").waitFor();
  assert.equal(await row("old1").count(), 0);

  // It acts on the line under the pointer, and never on one off the screen.
  await mark(2).hover();
  await press("Shift+U");
  await shown("start1");
  assert.equal(await row("old1").count(), 0);
  await press("Shift+U");
  await gone("start1");
  await row("keep20").locator(".source").click();
  await code.evaluate((el) => {
    el.scrollTop = el.scrollHeight;
  });
  await press("Shift+U");
  await press("Home");
  await shown("keep19");

  // Runs at both ends of the file.
  await mark(2).click();
  await shown("start1");
  assert.equal(await code.evaluate((el) => el.scrollTop), 0);
  await code.locator("#row-0").filter({ hasText: "start1" }).waitFor();
  assert.equal(await row("old1").count(), 0);
  await press("End");
  await mark(1).click();
  await press("End");
  await shown("end1");

  // Copying across two open runs takes the lines that are highlighted, not
  // the kept and folded ones between them.
  await press("Home");
  await row("start2")
    .locator(".source")
    .click({ position: { x: 11, y: 5 } });
  await press("Shift+ArrowDown");
  await copied("const start2 = pick(2);\nconst end1 = pick(1);\n");
  // A reference names the whole range, so its text has every line of it.
  config("set", "viewer.reference_format=with_text");
  const range = `${join(dir, "runs.js")}:2-${before.length} @ ${commit}`;
  await copied(`${range}\n${before.slice(1).join("\n")}`, "l");
  config("unset", "viewer.reference_format");

  // Another file folds them. A file with no lines left opens the same way.
  await page.locator('.file[data-path="emptied.js"]').click();
  await show.click();
  await shown("empty2");
  await row("empty2").locator(".source").click();
  await press("c");
  await field.fill("Is this file used?");
  await field.press("Control+Enter");
  await row("empty2").locator(".marker.comment").waitFor();
  await press("Shift+U");
  await show.waitFor();
  assert.ok(await show.evaluate((el) => el === document.activeElement));
  // It says that a comment is in there, and the key opens it.
  await page.locator(".empty").getByText("1 comment on the removed lines").waitFor();
  await thread();
  await about("base line 2");
  await field.press("Escape");
  await page.locator('.file[data-path="runs.js"]').click();
  await shown("keep1");
  assert.equal(await code.locator(".base").count(), 0);

  // Find goes on from an old line in Split to those after it, and then to the
  // first new one, which an old line without a new version has above it.
  const pairs = page.locator('.file[data-path="pairs.js"]');
  await pairs.click();
  await setLayout(page, "Split");
  await shown("was4");
  await press("Control+f");
  const query = page.getByLabel("Search in the file");
  await query.waitFor();
  // Another layout leaves the code of this short file where Find put it.
  await code.focus();
  const covered = await y("was1");
  for (const state of ["detached", "attached"]) {
    await press("s");
    await page.locator(".code.split").waitFor({ state });
    near(await y("was1"), covered, "a short file in another layout");
  }
  // Changes only shows its first change, which Find had covered.
  await press("z");
  await layout(page, "Changes only").waitFor();
  await shown("was1");
  const { y: edge } = await code.boundingBox();
  assert.ok((await y("was1")) > edge - 1, "the first change is above the view");
  await press("z");
  await layout(page, "Whole file").waitFor();
  await press("Control+f");
  const match = (text) => page.locator(".findBar").getByText(text, { exact: true }).waitFor();
  const back = async (text) => {
    await page.locator('.file[data-path="runs.js"]').click();
    await shown("keep1");
    await page.goBack();
    await shown("was4");
    await match(text);
  };
  for (const [name, side, text] of [
    ["now2", "head", "2 / 4"],
    ["was3", "base", "1 / 4"],
    ["was4", "base", "1 / 4"],
  ]) {
    await query.fill("");
    await query.fill("now");
    await match("0 / 4");
    await row(name).locator(`.${side} .source`).click();
    await back("0 / 4");
    await query.press("Enter");
    await match(text);
  }
  await query.fill("pick");
  await match("0 / 8");
  await row("was2").locator(".base .source").click();
  await back("0 / 8");
  await query.press("Enter");
  await match("2 / 8");
  // After Back and after another comparison it goes on from the match that the
  // reader is still at.
  await back("0 / 8");
  await query.press("Enter");
  await match("3 / 8");
  for (let i = 0; i < 2; i++) await query.press("Enter");
  await match("5 / 8");
  await code.focus();
  await press("d");
  await match("0 / 4");
  await query.press("Enter");
  await match("2 / 4");
  await code.focus();
  await press("d");
  await match("0 / 8");
  // A reader who has gone elsewhere since goes on from there, also with Find
  // closed meanwhile.
  await back("0 / 8");
  await row("was2").locator(".base .source").click();
  await query.press("Enter");
  await match("2 / 8");
  await page.locator('.file[data-path="runs.js"]').click();
  await shown("keep1");
  await code.focus();
  await press("Escape");
  await page.goBack();
  await shown("was4");
  await row("was4").locator(".base .source").click();
  await press("Control+f");
  await match("0 / 8");
  await query.press("Enter");
  await match("4 / 8");
  // Scrolling is going elsewhere too, once the match is out of view. Its row is
  // still there, a few lines above.
  await page.locator('.file[data-path="long.js"]').click();
  await shown("keep1");
  await query.fill("");
  await query.fill("pick");
  await match("0 / 610");
  for (let i = 0; i < 3; i++) await query.press("Enter");
  await match("3 / 610");
  await page.locator('.file[data-path="runs.js"]').click();
  await page.goBack();
  await shown("keep3");
  await match("0 / 610");
  await code.evaluate((el) => {
    el.scrollTop = 7 * parseFloat(getComputedStyle(el).lineHeight);
  });
  await query.press("Enter");
  await match("8 / 610");
  await code.focus();
  await press("Escape");
  await setLayout(page, "New only");

  // The code stays on screen in every frame while more of it loads.
  await page.locator('.file[data-path="long.js"]').click();
  await shown("keep1");
  await code.evaluate((el) => {
    el.scrollTop = 370 * parseFloat(getComputedStyle(el).lineHeight);
  });
  await mark(10).waitFor();
  const slow = (route) => setTimeout(() => route.continue(), 50);
  await page.route("**/owner/file_rows", slow);
  const blank = await mark(10).evaluate(
    (el) =>
      new Promise((done) => {
        el.click();
        let frames = 0;
        const step = () => {
          const text = document.querySelector(".code").textContent;
          if (!text.includes("const keep380 =")) frames++;
          if (text.includes("const old10 =")) done(frames);
          else requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      }),
  );
  assert.equal(blank, 0);
  await page.unroute("**/owner/file_rows", slow);

  // At the bottom of the screen the code moves up to show what opened.
  await page.locator('.file[data-path="tail.js"]').click();
  await shown("keep1");
  await press("End");
  await mark(20).click();
  await shown("cut5");
  const { y: top, height } = await code.boundingBox();
  assert.ok((await y("cut5")) + 10 < top + height, "the open lines are on screen");
  await press("Shift+U");
  await gone("cut1");
  // The card counts the lines that a low window leaves out.
  const size = page.viewportSize();
  await page.setViewportSize({ width: 920, height: 340 });
  await press("End");
  await mark(20).hover();
  await card.waitFor();
  const [seen, more] = await card.evaluate((el) => {
    const { bottom } = el.querySelector(".removedLines").getBoundingClientRect();
    const rows = [...el.querySelectorAll(".row")];
    return [
      rows.filter((row) => row.getBoundingClientRect().bottom < bottom + 1).length,
      parseInt(el.querySelector(".hint").textContent, 10),
    ];
  });
  assert.ok(seen < 12, `a low window shows ${seen} lines`);
  assert.equal(seen + more, 20);
  await page.setViewportSize(size);

  // The runs around the only line left open and fold together.
  await page.locator('.file[data-path="only.js"]').click();
  await code.locator(".source").filter({ hasText: "keep();" }).waitFor();
  const spot = await mark(3).boundingBox();
  const click = () => page.mouse.click(spot.x + spot.width / 2, spot.y + spot.height / 2);
  await click();
  await shown("cut1");
  await shown("cut3");
  // A selection up to the second run ends with the first run's last line.
  const start = { position: { x: 11, y: 5 } };
  await row("cut2").locator(".source").click(start);
  const told = page.waitForResponse(
    (r) =>
      r.url().endsWith("/owner/viewer_state") &&
      r.request().postDataJSON().context?.selection?.end.line > 2,
  );
  await row("cut3")
    .locator(".source")
    .click({ ...start, modifiers: ["Shift"] });
  assert.deepEqual((await told).request().postDataJSON().context.selection.end, {
    line: 3,
    column: 1,
  });
  await copied("const cut2 = pick(2);\n");
  await click();
  await gone("cut1");
  assert.equal(await row("cut3").count(), 0);

  // The code moves sideways as far as an open line needs, and no further.
  await page.locator('.file[data-path="wide.js"]').click();
  await shown("keep1");
  if (await code.evaluate((el) => el.classList.contains("wrap"))) await press("y");
  const reach = (test) =>
    page.waitForFunction(
      `(() => { const max = Number(document.querySelector(".panBar").ariaValueMax); return ${test}; })()`,
    );
  await page.locator(".code:not(.wrap)").waitFor();
  await reach("max === 0");
  // The scroll bar takes some height, and leaves an open list where it is.
  await uses("keep30");
  await stays("keep4", async () => {
    await count(1);
    await shown("wide1");
    await reach("max > 0");
  });
  await press("Escape");
  await list.waitFor({ state: "detached" });
  await row("wide1").hover();
  await page.mouse.wheel(1e5, 0);
  await page.waitForFunction(() => {
    const source = [...document.querySelectorAll(".code .base .source")].find((el) =>
      el.textContent.includes("wide1"),
    );
    const { right } = source.getBoundingClientRect();
    const end = source.querySelector(".ink").getBoundingClientRect().right;
    const room = right - end - parseFloat(getComputedStyle(source).paddingRight);
    return room > -1 && room < 16;
  });
  await press("Shift+U");
  await gone("wide1");
  await reach("max === 0");

  // An old line of a deleted file is not carried to another old file.
  put("gone.js", some("cut", 1, 60));
  const { review_id, url } = agent("submit", {
    repo: dir,
    head: "WORKTREE",
    mode: "non_blocking",
    items: [{ path: "gone.js" }],
  });
  put("gone.js", [...some("more", 1, 20), ...some("cut", 1, 60)]);
  agent("revise", { review_id, head: "WORKTREE" });
  unlinkSync(join(dir, "gone.js"));
  agent("revise", { review_id, head: "WORKTREE" });
  await page.goto(url);
  const open = async (revision, count) => {
    await since(page, revision);
    if (count === 60) {
      await page.locator('.file[data-path="gone.js"]').click();
      await setLayout(page, "New only");
    }
    await button(`Show ${count} removed lines`).click();
    await shown("cut1");
  };
  await open(1, 60);
  await row("cut7").locator(".source").click();
  await active("cut7").waitFor();
  await open(2, 80);
  await active("more1").waitFor();
  phase("client live tree");
  await liveTree(page, { dir, git, put, some, config }, phase);
  if ((await code.evaluate((el) => el.classList.contains("wrap"))) !== wrapped) await press("y");
}
