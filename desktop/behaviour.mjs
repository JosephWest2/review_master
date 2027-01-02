import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { saved } from "./installation.mjs";
import { point } from "./navigation.mjs";
import { news } from "./responses.mjs";

// How a window opens by default, and with every one of these settings changed.
const usual = {
  "viewer.side_panel": true,
  "viewer.reading_list": true,
  "viewer.hide_read": false,
  "explorer.open": true,
  "explorer.changed_only": false,
  "explorer.hide_read": false,
  "explorer.join_folders": true,
  "search.match_case": false,
  "search.whole_word": false,
  "search.regex": false,
  "search.changed_only": false,
};
const other = Object.fromEntries(Object.entries(usual).map(([key, value]) => [key, !value]));

// Read each of them from what the window shows. Hidden parts keep their state.
function opening() {
  const pressed = (name) =>
    document.querySelector(`[aria-label="${name}"]`)?.getAttribute("aria-pressed") === "true";
  const open = (part) => !document.querySelector(part)?.hidden;
  const paths = [...document.querySelectorAll(".file")].map((row) => row.dataset.path);
  return {
    "viewer.side_panel": open(".workspace > aside"),
    "viewer.reading_list": open(".items"),
    "viewer.hide_read": !document.querySelector('[data-item="read"]'),
    "explorer.open": open(".tree"),
    "explorer.changed_only": !paths.includes("keep.md"),
    "explorer.hide_read": !!document.querySelector('[aria-label="Show read files"]'),
    "explorer.join_folders": !paths.includes("main"),
    "search.match_case": pressed("Match case"),
    "search.whole_word": pressed("Whole word"),
    "search.regex": pressed("Regular expression"),
    "search.changed_only": !!document.querySelector(".findBar input:checked"),
  };
}

export async function behaviourSettings(page, root, env, rvw) {
  const repo = join(root, "choices");
  mkdirSync(join(repo, "main/java"), { recursive: true });
  const run = (binary, args, input) =>
    execFileSync(binary, args, {
      cwd: repo,
      env: { ...env, RVW_SESSION: "settings-test" },
      encoding: "utf8",
      input,
      timeout: 15000,
    });
  const agent = (name, input) =>
    JSON.parse(run(rvw, [name, "--input", "-", "--json"], JSON.stringify(input)));
  const keys = { global: new Set(), repo: new Set() };
  const config = (changes, layer) => {
    const where = layer === "repo" ? ["--repo", "."] : [];
    run(rvw, ["config", "set", ...where, "--changes", JSON.stringify(changes)]);
  };
  const set = (values, layer = "global") => {
    for (const key of Object.keys(values)) keys[layer].add(key);
    config(
      Object.entries(values).map(([key, value]) => ({ key, value })),
      layer,
    );
  };
  const commit = () => {
    const identity = ["-c", "user.name=Example", "-c", "user.email=example@example.invalid"];
    run("git", ["add", "."]);
    run("git", [...identity, "commit", "-qm", "Choices"]);
    return run("git", ["rev-parse", "HEAD"]).trim();
  };
  const put = (name, text) => writeFileSync(join(repo, name), text);
  run("git", ["init", "-q", "-b", "main"]);
  put("keep.md", "# Keep\n\nPears\n");
  put("guide.md", "# Guide\n\nPears\n");
  put("main/java/one.js", "let one;\n");
  const body = Array.from({ length: 30 }, (_, i) => `  // Step ${i + 1}\n`).join("");
  const code = `count();\n\n// Counts the pears.\nfunction count() {\n${body}}\n`;
  put("code.js", code);
  const base = commit();
  put("guide.md", "# Guide\n\nApples\n");
  put("main/java/one.js", "let two;\n");
  put("code.js", `${code}count();\n`);
  const head = commit();
  const submit = (title, input = {}) =>
    agent("submit", { repo, base, head, title, mode: "blocking", ...input });

  // Change settings and wait until the open window has read them.
  const live = async (values) => {
    const read = page.waitForResponse(
      (r) =>
        r.url().endsWith("/owner/find_settings") &&
        r.request().postDataJSON().keys?.includes("notify.brief_ms"),
    );
    set(values);
    await (await read).finished();
    await page.evaluate(() => new Promise(requestAnimationFrame));
  };

  const find = (selector) => page.locator(selector);
  const button = (name) => page.getByRole("button", { name, exact: true });
  const press = (key) => page.keyboard.press(key);
  const current = (id) => find(`.item.current[data-item="${id}"]`).waitFor();
  async function shows(read, expected) {
    const until = Date.now() + 5000;
    for (let state = await page.evaluate(read); ; state = await page.evaluate(read)) {
      try {
        return assert.deepEqual(state, expected);
      } catch (error) {
        if (Date.now() > until) throw error;
      }
      await page.waitForTimeout(20);
    }
  }

  const two = [
    [1, 1],
    [20, 21],
  ];
  const items = [
    { id: "read", path: "main/java/one.js" },
    {
      id: "ranges",
      path: "code.js",
      lines: two,
      note: "Count.\n\n- Pears\n- Apples",
    },
    { id: "guide", path: "guide.md" },
    { id: "keep", path: "keep.md" },
    { id: "again", path: "code.js", lines: two },
    { id: "last", path: "code.js", lines: [[2, 3]] },
  ];
  const first = submit("Choice B", { items });
  const { review_id } = first;
  const savedChecks = (count) =>
    saved(() => agent("status", { review_id }).review.items.read, count);
  const box = (id) => find(`[data-item="${id}"]`).getByRole("checkbox");
  const range = (n) => find(".items .rangeRow").getByRole("checkbox").nth(n);
  const size = page.viewportSize();
  const savedRanges = (count) =>
    saved(
      () =>
        agent("status", { review_id })
          .revision.items.flatMap((item) => item.progress?.ranges ?? [])
          .filter((part) => part.read).length,
      count,
    );
  // Wait until a click's own writes are saved and the list is read again after them.
  // The window has then gone on if it is going to.
  // The route is set before the page loads, because a loaded page can send its
  // next request past one that was only just set.
  const checks = /\/owner\/check_(item|range)$/;
  let write;
  await page.route(checks, (route) => (write ? write(route) : route.continue()));
  const ticked = async (act, writes = 1, delay = 0) => {
    const again = ["inbox", "get_review"].map((name) =>
      page.waitForRequest((r) => !writes && r.url().includes(`/owner/${name}`)),
    );
    write = async (route) => {
      await page.waitForTimeout(delay);
      const response = await route.fetch();
      writes--;
      await route.fulfill({ response });
    };
    await act();
    for (const request of await Promise.all(again)) await (await request.response()).finished();
    write = undefined;
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => setTimeout(done))));
  };
  await page.setViewportSize({ width: 1024, height: 677 });

  // What a repository opens with, and how its files and changes show. It ends as it
  // began, in the working tree without a comparison.
  async function opened() {
    const files = () => [...document.querySelectorAll(".file")].map((row) => row.dataset.path);
    const path = (name) => find(".path .name").getByText(name, { exact: true }).waitFor();
    const reopen = async () => {
      await press("Shift+l");
      await button("Explore choices").click();
      await find(".launcher").waitFor({ state: "detached" });
    };
    const against = (name) => button("Compare with").getByText(name, { exact: true }).waitFor();
    const mixed = ["", "code.js", "guide.md", "keep.md", "main/java"];
    await shows(files, mixed);
    // The open file is found again, unless the tree is to stay where it is.
    const open = async (name) => {
      await press("Control+p");
      await page.getByRole("combobox", { name: "Find a file" }).fill(name);
      await find(".finder .chosen").filter({ hasText: name }).waitFor();
      await press("Enter");
      await path(name);
    };
    await live({ "explorer.follow": false, "viewer.refresh_ms": 500 });
    await open("one.js");
    await page.waitForTimeout(100);
    await shows(files, mixed);
    await live({ "explorer.follow": true });
    await shows(files, [...mixed, "main/java/one.js"]);
    await reopen();

    // The changed files are gone through in the order of the explorer.
    await live({ "explorer.order": "folders_first" });
    await shows(files, ["", "main/java", "main/java/one.js", ...mixed.slice(1, 4)]);
    set({ "viewer.explore_compare": "HEAD~1" });
    await reopen();
    await against("HEAD~1");
    await path("one.js");
    await press("j");
    await path("code.js");
    await live({ "explorer.order": "path" });
    await press("k");
    await find(".messages").getByText("This is the first changed file").waitFor();
    set({ "viewer.explore_compare": "gone" }, "repo");
    await reopen();
    await against("None");
    // It is said once: opened again, and not for a repository that was left at once.
    const uncompared = find(".messages > div").filter({ hasText: "without the comparison" });
    await uncompared.waitFor();
    await reopen();
    await uncompared.waitFor();
    assert.equal(await uncompared.count(), 1);
    await live({ "notify.seconds": 1 });
    await uncompared.waitFor({ state: "detached" });
    await live({ "notify.seconds": 0 });
    const held = Promise.withResolvers();
    const asked = Promise.withResolvers();
    await page.route("**/owner/get_exploration", async (route) => {
      asked.resolve();
      await held.promise;
      await route.continue();
    });
    await press("Shift+l");
    await button("Explore choices").click();
    await asked.promise;
    await find(".entry").filter({ hasText: "Notice 4" }).locator("button").first().click();
    await page.unroute("**/owner/get_exploration");
    held.resolve();
    await find(".top h1").getByText("Notice 4").waitFor();
    await page.waitForTimeout(200);
    assert.equal(await uncompared.count(), 0);
    set({ "viewer.explore_compare": "none" }, "repo");
    set({ "viewer.explore_compare": "none" });
    await reopen();

    // The lines on screen wait for Reload, or come by themselves.
    await open("code.js");
    const line = (text) => find(".code .row").getByText(text).first();
    const banner = find(".banner").getByText("Changed on disk");
    put("code.js", code.replace("Counts the pears", "Once"));
    await banner.waitFor();
    assert.equal(await line("Once").count(), 0);
    await live({ "viewer.changed_file": "reload" });
    await line("Once").waitFor();
    assert.equal(await banner.count(), 0);
    // Not under a comment that is being written.
    await line("Step 3").hover();
    await press("c");
    await find(".blurb textarea").waitFor();
    put("code.js", code.replace("Counts the pears", "Twice"));
    await page.waitForTimeout(800);
    assert.equal(await line("Twice").count(), 0);
    await press("Escape");
    await line("Twice").waitFor();
    run("git", ["checkout", "-q", "."]);
    await line("Twice").waitFor({ state: "detached" });
    await live({ "viewer.changed_file": "ask", "viewer.refresh_ms": 1500 });
  }

  try {
    // An open window follows each change until its reader chooses.
    // A wide one has room for the card of a note beside the first line.
    await page.setViewportSize({ width: 1600, height: 677 });
    await page.goto(first.items[1].url);
    await find(".note.expanded").waitFor();
    await page.setViewportSize({ width: 1024, height: 677 });
    await box("read").click();
    await savedChecks(1);
    await button("Search all files").click();
    await shows(opening, usual);
    await live(other);
    await shows(opening, other);
    await button("Toggle left panel").click();
    await button("Show read items").click();
    await button("Show read files").click();
    await button("Match case").click();
    await button("Whole word").click();
    await button("Regular expression").click();
    await find(".findBar").getByLabel("Changed files").click();
    await find(".reading .heading").click();
    await find(".files .heading").click();
    await find(".files .filter").click();
    await find(".filters").getByLabel("Changed only").click();
    const chosen = { ...usual, "explorer.join_folders": false };
    await shows(opening, chosen);
    await live({ "viewer.side_panel": true, "search.regex": false });
    await live({ "viewer.side_panel": false, "search.regex": true });
    await shows(opening, chosen);
    // The panel stays while its filter is in use and the window changes form.
    for (const width of [900, 1024]) {
      await page.setViewportSize({ width, height: 677 });
      await page.evaluate(
        () => new Promise((done) => requestAnimationFrame(() => setTimeout(done))),
      );
      assert.ok(await find(".filters input:focus").isVisible(), `${width} px`);
    }
    // A name shows its folders when the setting asks for them.
    const folders = () =>
      ["read", "ranges"].map(
        (id) => document.querySelector(`[data-item="${id}"] .folder`)?.textContent,
      );
    for (const [shown, folder] of [
      ["name", undefined],
      ["folder", "java"],
      ["path", "main/java"],
    ]) {
      await live({ "viewer.list_paths": shown });
      await shows(folders, [folder, undefined]);
    }
    // An entry unfolds its folder in the explorer only while that follows.
    const inTree = () => !!document.querySelector('.file[data-path="main/java/one.js"]');
    await live({ "explorer.follow": false });
    await find('[data-item="read"] .itemLink').click();
    await find(".path .name").getByText("one.js").waitFor();
    await page.waitForTimeout(100);
    await shows(inTree, false);
    await live({ "explorer.follow": true });
    await shows(inTree, true);
    await find('[data-item="ranges"] .itemLink').click();
    await current("ranges");
    await page.reload();
    await button("Search all files").click();
    await shows(opening, other);
    await live(usual);
    await button("Close search").click();
    await shows(opening, usual);

    // Checking off with x, with the box and with the last range.
    await press("x");
    await current("guide");
    await live({ "review.after_check": "stay" });
    await button("Check off").waitFor();
    await ticked(() => press("x"));
    await savedChecks(3);
    await press("j");
    await current("keep");
    await live({ "review.after_check": "always_next" });
    await button("Check off and next").waitFor();
    // A box ticked and unticked again before the first write is saved stays.
    const twice = async () => {
      await box("keep").click();
      await box("keep").click();
    };
    await ticked(twice, 2, 300);
    await savedChecks(3);
    await current("keep");
    await box("keep").click();
    await current("again");
    await box("guide").click();
    await savedChecks(3);
    await ticked(() => box("guide").click());
    await savedChecks(4);
    await current("again");
    await ticked(() => range(2).click());
    await savedRanges(3);
    await find(".items .fold").nth(1).getByText("1/2").waitFor();
    // With nothing behind it, the panel's own background shows.
    const layers = await find(".items .fold")
      .first()
      .evaluate((el) => getComputedStyle(el).backgroundImage);
    assert.equal(layers, "none");
    await current("again");
    await range(3).click();
    await current("last");
    await live({ "review.after_check": "next_with_x" });

    // Names, the second pane and the lists a reader can return to.
    await find('[data-item="last"] .itemLink').click();
    await find(".code:focus").waitFor();
    const started = performance.now();
    await point(page, "count();", "count");
    await find(".signature").waitFor();
    const card = performance.now() - started;
    await press("v");
    await find(".secondPane .currentRange").waitFor();
    await press("q");
    await live({ "viewer.hover_cards": false, "viewer.second_pane": "bottom" });
    await find(".signature").waitFor({ state: "detached" });
    await page.mouse.move(0, 0);
    await point(page, "count();", "count");
    // Allow well over the time the card above took from the same start.
    await page.waitForTimeout(Math.max(400, 3 * card));
    assert.equal(await find(".signature").count(), 0);
    await press("v");
    await find('.panes[data-place="bottom"] .secondPane .currentRange').waitFor();
    // The key moves it, and the setting keeps that.
    await press("Shift+V");
    await find('.panes[data-place="right"]').waitFor();
    await live({ "viewer.second_pane": "bottom" });
    await find('.panes[data-place="bottom"]').waitFor();
    await press("q");
    await button("Search all files").click();
    const search = async (text) => {
      await find('.findBar input:not([type="checkbox"])').first().fill(text);
      await find(".locations").getByText(`Search · ${text}`).waitFor();
      await find(".locations .results button").first().waitFor();
    };
    for (const text of ["Pears", "Apples", "Keep"]) await search(text);
    // The first option names the menu. A lower limit drops lists already closed.
    const earlier = page.getByLabel("Earlier lists").locator("option");
    assert.equal(await earlier.count(), 3);
    await live({ "viewer.earlier_lists": 1 });
    assert.equal(await earlier.count(), 2);
    await search("Pears");
    assert.equal(await earlier.count(), 2);
    await button("Close search").click();

    // Timers and alerts. Nothing here may reach the real desktop.
    await page.evaluate(() => {
      window.timers = [];
      window.alerts = [];
      for (const name of ["setTimeout", "setInterval"]) {
        const start = window[name];
        window[name] = (run, ms, ...rest) => {
          window.timers.push(ms);
          return start(run, ms, ...rest);
        };
      }
      Object.defineProperty(navigator, "clipboard", {
        value: { async write() {} },
      });
      window.Notification = class {
        static permission = "granted";
        constructor(title) {
          window.alerts.push(title);
        }
      };
    });
    await live({ "notify.brief_ms": 1234, "viewer.refresh_ms": 1500 });
    await find(".path").click();
    await page.waitForFunction(() => window.timers.includes(1234));
    const notices = () => {
      const titles = [...document.querySelectorAll(".messages > div")]
        .map((notice) => notice.textContent.match(/\w+ review · Notice \d/)?.[0])
        .filter(Boolean);
      return [titles.toSorted(), window.alerts.toSorted()];
    };
    const told = ["Blocking review · Notice 2"];
    const announced = [];
    const announce = (title, mode) => announced.push(submit(title, { mode }).review_id);
    announce("Notice 1", "non_blocking");
    announce("Notice 2", "blocking");
    await shows(notices, [told, told]);
    set({ "notify.blocking": false, "notify.non_blocking": true });
    // Nothing shows that the page has read the settings for one it does not tell.
    const untold = page.waitForResponse(
      (r) =>
        r.url().endsWith("/owner/find_settings") &&
        r.request().postDataJSON().keys?.[0] === "notify.blocking",
    );
    announce("Notice 3", "blocking");
    announce("Notice 4", "non_blocking");
    told.push("New review · Notice 4");
    await shows(notices, [told, told]);
    await (await untold).finished();
    // The review's repository can differ.
    set({ "notify.blocking": true, "notify.desktop_alerts": false }, "repo");
    announce("Notice 5", "blocking");
    await shows(notices, [
      ["Blocking review · Notice 2", "Blocking review · Notice 5", told[1]],
      told,
    ]);
    // A notice follows its review, and goes with it.
    agent("amend", {
      review_id: announced[1],
      revision: 1,
      title: "Notice 6",
      mode: "non_blocking",
    });
    await shows(notices, [["Blocking review · Notice 5", told[1], "New review · Notice 6"], told]);
    agent("withdraw", { review_id: announced[1] });
    await shows(notices, [["Blocking review · Notice 5", told[1]], told]);
    // It is away while an answer can still be undone.
    const refreshed = (word) =>
      agent("amend", { review_id: announced.at(-1), revision: 1, title: `Notice 5 ${word}` });
    await page.evaluate((id) => {
      const send = window.fetch;
      window.answered = true;
      window.fetch = async (url, ...rest) => {
        const response = await send(url, ...rest);
        if (!window.answered || !url.startsWith("/owner/inbox/")) return response;
        const inbox = await response.json();
        const at = inbox.queue.findIndex((e) => e.review.id === id);
        inbox.history.push(...inbox.queue.splice(at, 1));
        return Response.json(inbox);
      };
    }, announced.at(-1));
    refreshed("once");
    await shows(notices, [[told[1]], told]);
    await page.evaluate(() => {
      window.answered = false;
    });
    refreshed("again");
    await shows(notices, [["Blocking review · Notice 5", told[1]], told]);
    // They can go by themselves, the ones on screen too. An error never does, nor
    // what asks for something.
    await page.evaluate(() => {
      document.dispatchEvent(new CustomEvent("rvw-stopped", { detail: "Pears stopped" }));
      document.dispatchEvent(new Event("rvw-updated"));
    });
    set({ "notify.seconds": 1 });
    await shows(notices, [[], told]);
    await page.waitForTimeout(1100);
    assert.ok(await page.getByText("Pears stopped").isVisible());
    const updated = page.locator(".messages > div").filter({ hasText: "was updated" });
    await updated.getByRole("button", { name: "Dismiss" }).click();
    set({ "notify.seconds": 0 });
    // Only a working tree is looked at again.
    assert.ok(!(await page.evaluate(() => window.timers.includes(1500))));
    await press("Shift+l");
    // The start page lists the reviews, so no notice covers it. Another year is named.
    await shows(notices, [[], told]);
    const entry = (title) => find(".entry").filter({ hasText: title });
    assert.doesNotMatch(await entry("Notice 4").textContent(), /\b20\d\d\b/);
    await page.evaluate(() => {
      const send = window.fetch;
      window.fetch = async (url, ...rest) => {
        const response = await send(url, ...rest);
        if (!url.startsWith("/owner/inbox/")) return response;
        const inbox = await response.json();
        for (const { review } of inbox.queue) review.updated = Date.UTC(2001, 5, 5);
        return Response.json(inbox);
      };
    });
    // The place that new reviews are counted from moves on past the last one once all of
    // them were seen. An answer that was still on its way can move it before that.
    const seen = async () => {
      const unseen = () =>
        page.evaluate(async () => {
          const { owner } = await import("/session.js");
          const inbox = await owner("inbox", { after: sessionStorage["rvw.launcher"] });
          return (await inbox.json()).arrivals;
        });
      const until = Date.now() + 5000;
      for (let n = await unseen(); n; n = await unseen()) {
        assert.ok(Date.now() < until, `${n} new reviews were not seen`);
        await page.waitForTimeout(50);
      }
    };
    announce("Notice 7", "blocking");
    await entry("Notice 7").getByText(/2001/).waitFor();
    await seen();
    // One that a filter hides is told of here, and has its notice afterwards.
    await page.getByLabel("Blocking filter").selectOption("non_blocking");
    const hidden = button("1 new not shown");
    announce("Notice 8", "blocking");
    await hidden.waitFor();
    announce("Notice 9", "blocking");
    await button("2 new not shown").waitFor();
    agent("withdraw", { review_id: announced.pop() });
    await hidden.waitFor();
    assert.equal(await entry("Notice 8").count(), 0);
    // It fills its bar.
    const [gear, bar] = [button("Settings").last(), find(".launcher header")];
    assert.equal((await gear.boundingBox()).height, (await bar.boundingBox()).height);
    // What was wrong with a path goes with its text.
    const input = find(".launcher input");
    await input.fill("/no-such-folder");
    await input.press("Enter");
    const missing = find(".messages .bar").filter({ hasText: "/no-such-folder is not there" });
    await missing.waitFor();
    await input.press("x");
    await missing.waitFor({ state: "detached" });
    await input.fill("");
    await button("Explore choices").click();
    await page.waitForFunction(() => window.timers.includes(1500));
    await shows(notices, [["Blocking review · Notice 8"], told]);
    assert.equal(await find(".top .arrivals").textContent(), "1");
    // It is no news once it was seen, nor is one that the button brought out.
    await press("Shift+l");
    await entry("Notice 8").waitFor();
    await seen();
    await page.getByLabel("Blocking filter").selectOption("non_blocking");
    announce("Notice 0", "blocking");
    await hidden.click();
    await entry("Notice 0").waitFor();
    await seen();
    await button("Explore choices").click();
    await find(".launcher").waitFor({ state: "detached" });
    await shows(notices, [[], told]);
    assert.equal(await find(".top .arrivals").count(), 0);
    await opened();
    for (const id of announced) if (id !== announced[1]) agent("withdraw", { review_id: id });

    // Files, notes and the summary as the next review opens.
    set({
      "viewer.expand_notes": false,
      "viewer.open_summary": "always",
      "viewer.markdown": "source",
    });
    const plain = submit("Choice C", { mode: "non_blocking", base: null, items: [items[3]] });
    await page.goto(plain.items[0].url);
    await find(".code .row").first().waitFor();
    assert.equal(await find(".document").count(), 0);
    set({ "viewer.markdown": "rendered" }, "repo");
    await page.goto(first.items[2].url);
    await find(".document h1").waitFor();
    await find(".summary").waitFor();
    await press("Escape");
    await page.setViewportSize({ width: 1600, height: 677 });
    await press("k");
    await find('.code[aria-label="code.js"] .row').first().waitFor();
    await button("Expand").waitFor();
    await page.setViewportSize({ width: 1024, height: 677 });

    // The launcher, then where an answer leads.
    const launcher = () => {
      const value = (name) => document.querySelector(`[aria-label="${name}"]`)?.value;
      return [
        value("Sort reviews"),
        value("Blocking filter"),
        document.querySelector(".queue > .flex [aria-pressed]")?.getAttribute("aria-pressed"),
        document.querySelector(".resolved")?.getAttribute("aria-expanded"),
        [...document.querySelectorAll(".entry > button:first-child > .cut")]
          .map((title) => title.textContent.match(/Choice \w/)?.[0])
          .filter(Boolean),
      ];
    };
    const waiting = submit("Choice A", {
      items: [items[2], { path: "guide.md", base_lines: [[3, 3]] }],
    });
    await press("Shift+l");
    const queue = ["Choice A", "Choice B", "Choice C"];
    await shows(launcher, [
      "newest",
      "any",
      "false",
      "false",
      ["Choice A", "Choice C", "Choice B"],
    ]);
    await live({ "launcher.sort": "title", "launcher.show_resolved": true });
    await shows(launcher, ["title", "any", "false", "true", queue]);
    await live({ "launcher.sort": "oldest", "launcher.mode": "blocking" });
    await shows(launcher, ["oldest", "blocking", "false", "true", ["Choice B", "Choice A"]]);
    await page.getByLabel("Blocking filter").selectOption("non_blocking");
    await live({ "launcher.flagged_only": true });
    await shows(launcher, ["oldest", "non_blocking", "true", "true", []]);
    await press("Escape");
    await press("Shift+l");
    await shows(launcher, ["oldest", "blocking", "true", "true", []]);
    await press("Escape");

    await live({ "review.undo_ms": 0, "review.after_answer": "next_review" });
    const answer = async () => {
      await press("r");
      await press("1");
      await button(/Record response/).click();
    };
    await answer();
    await page.waitForURL((url) => url.href.startsWith(waiting.url));
    await live({ "review.after_answer": "stay" });
    await find(".summary").waitFor();
    await press("Escape");
    // Old lines are only in the source.
    await find(".document h1").waitFor();
    await press("j");
    await find(".code .base.range").waitFor();
    // Going back and forward returns to the code, without the summary.
    await page.goBack();
    await current("guide");
    await page.goBack();
    const title = (text) => find(".top h1").getByText(text).waitFor();
    await title("Choice B");
    assert.equal(await find(".summary").count(), 0);
    await page.goForward();
    await title("Choice A");
    // Another revision of the same review keeps the way its files open.
    agent("revise", { review_id: waiting.review_id, base, head, notes: "Again" });
    const newer = news(page);
    await newer.click();
    await newer.waitFor({ state: "hidden" });
    await press("k");
    await find(".document h1").waitFor();
    assert.equal(await find(".summary").count(), 0);
    await answer();
    await find(".top .response").waitFor();
    assert.equal(await find(".launcher").count(), 0);
    agent("withdraw", { review_id: plain.review_id });

    // The answer is delivered during a reload, and the queue is read last.
    await live({
      "review.undo_ms": 2000,
      "review.after_answer": "next_review",
      "viewer.open_summary": "never",
    });
    const [last, waits, next] = ["D", "E", "F"].map((name) => submit(`Choice ${name}`));
    await page.goto(last.url);
    // A reader who goes back before the queue is read stays there.
    for (const [from, leaves] of [
      [last, false],
      [next, true],
    ]) {
      await find(".code .row, .document").first().waitFor();
      await answer();
      await find(".top .hold").waitFor();
      const review = Promise.withResolvers();
      const queue = Promise.withResolvers();
      const after = (held) => async (route) => {
        await held.promise;
        await route.continue();
      };
      await page.route("**/owner/get_review", after(review));
      await page.route(/\/owner\/inbox/, after(queue));
      try {
        await page.reload();
        const status = () => agent("status", { review_id: from.review_id }).review.status;
        await saved(() => Number(status() === "responded"), 1);
        review.resolve();
        await find(".top .response").waitFor();
        if (leaves) {
          await page.goBack();
          await title("Choice D");
        }
      } finally {
        review.resolve();
        queue.resolve();
        await page.unroute("**/owner/get_review");
        await page.unroute(/\/owner\/inbox/);
      }
      if (leaves) {
        await find(".top .arrivals").waitFor();
        await page.waitForTimeout(200);
      }
      await title(leaves ? "Choice D" : "Choice F");
    }
    agent("withdraw", { review_id: waits.review_id });

    // What Changes only shows, where a jump lands and what comes after the last change.
    const long = (...edited) =>
      Array.from({ length: 200 }, (_, i) =>
        edited.includes(i + 1) ? `edited(${i + 1});\n` : `line(${i + 1});\n`,
      ).join("");
    put("long.js", long());
    put("other.js", long());
    const many = (word) =>
      Array.from({ length: 2000 }, (_, i) => `${(i + 1) % 20 ? "line" : word}(${i + 1});\n`);
    put("z.js", many("line").join(""));
    const older = commit();
    put("long.js", long(60, 120));
    put("other.js", long(90));
    put("z.js", many("edited").join(""));
    const changes = { base: older, head: commit(), mode: "non_blocking" };
    const open = async (layout, input) => {
      set({ "viewer.default_layout": layout });
      const review = submit("Changes", { ...changes, ...input });
      await page.goto(review.url);
      return review.review_id;
    };
    const sized = (kind, rows) => find(`.code${kind} .row[aria-setsize="${rows}"]`).first();
    const active = (path, line) =>
      find(`.code[aria-label="${path}"] .row.active`)
        .filter({ hasText: `(${line});` })
        .waitFor();
    set({ "viewer.context_lines": 0 });
    const alone = await open("split_changes_only");
    await sized(".split", 5).waitFor();
    await live({ "viewer.context_lines": 5 });
    await sized(".split", 25).waitFor();
    await active("long.js", 60);
    await live({ "viewer.after_last_change": "first" });
    await press("Alt+ArrowDown");
    await active("long.js", 120);
    await press("Alt+ArrowDown");
    await active("long.js", 60);
    await live({ "viewer.after_last_change": "stop" });
    await press("Alt+ArrowUp");
    await find(".messages").getByText("No earlier change in this file").waitFor();
    await active("long.js", 60);
    // Another review, with a reading list.
    const listed = await open("new_changes_only", { items: [{ id: "long", path: "long.js" }] });
    await sized(":not(.split)", 25).waitFor();
    await press("z");
    await sized(":not(.split)", 200).waitFor();
    // With a list the keys go round in the file.
    await live({ "viewer.after_last_change": "usual" });
    for (const [place, least, most] of [
      ["top", -0.01, 0.05],
      ["center", 0.4, 0.55],
    ]) {
      await live({ "viewer.jump_position": place });
      await press("Home");
      await active("long.js", 1);
      await press("Alt+ArrowUp");
      await active("long.js", 120);
      const at = await find(".code").evaluate((el) => {
        const row = el.querySelector(".row.active").getBoundingClientRect();
        return (row.top - el.getBoundingClientRect().top) / el.clientHeight;
      });
      assert.ok(at > least && at < most, `${place} puts the line at ${at} of the pane`);
    }
    // Changes only leaves this line out. Back is where it was, unless one moved.
    const code = find(".code");
    const height = () =>
      find(".code .row.active").evaluate(
        (row) => row.getBoundingClientRect().top - row.closest(".code").getBoundingClientRect().top,
      );
    await code.evaluate((el) => {
      el.scrollTop = el.scrollHeight;
    });
    // High in the pane, where no notice covers it.
    await find(".code .source").filter({ hasText: "(176);" }).click();
    await active("long.js", 176);
    const before = await height();
    const turn = async (rows) => {
      await press("z");
      await sized(":not(.split)", rows).waitFor();
    };
    await turn(25);
    await active("long.js", 125);
    await turn(200);
    await active("long.js", 176);
    assert.ok(Math.abs((await height()) - before) <= 1, `${await height()}, not ${before}`);
    await turn(25);
    await press("ArrowUp");
    await active("long.js", 124);
    await turn(200);
    await active("long.js", 124);
    await press("Home");
    await press("Alt+ArrowUp");
    await active("long.js", 120);
    await press("Alt+ArrowDown");
    await active("long.js", 60);
    await press("Alt+ArrowUp");
    await active("long.js", 120);
    await live({ "viewer.after_last_change": "next_file" });
    await press("Alt+ArrowDown");
    await active("other.js", 90);
    await press("Alt+ArrowDown");
    await active("z.js", 20);
    // Where a line stands in the pane. Without one, all that show in it, also in part, as
    // the first of them can be the one that stays.
    const stands = (line) =>
      find(".code").evaluate((el, line) => {
        const pane = el.getBoundingClientRect();
        const rows = [...el.querySelectorAll(".row")]
          .map((row) => [row.textContent.match(/\((\d+)\);/)?.[1], row.getBoundingClientRect()])
          .filter(([n, box]) => n && box.bottom > pane.top + 1 && box.top < pane.bottom - 1)
          .map(([n, box]) => [Number(n), box.top - pane.top]);
        return line ? rows.find(([n]) => n === line)?.[1] : rows;
      }, line);
    const near = async (line, was) => {
      const now = await stands(line);
      assert.ok(Math.abs(now - was) < 2, `line ${line} went from ${was} to ${now}`);
    };
    // The cursor on a line that goes moves to the nearest one that stays, in its place.
    await press("z");
    await find(".code .leftOut").first().waitFor();
    await press("End");
    for (let i = 0; i < 10; i++) await press("Alt+ArrowUp");
    for (let i = 0; i < 3; i++) await press("ArrowDown");
    await active("z.js", 1803);
    let was = await stands(1801);
    await live({ "viewer.context_lines": 1 });
    await active("z.js", 1801);
    await near(1801, was);
    // Without one on screen, the first line that stays does not move.
    await find(".code").evaluate((el) => {
      el.scrollTop -= 3 * el.clientHeight;
    });
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => setTimeout(done))));
    const [kept, at] = (await stands()).find(([line]) => line % 20 === 0);
    await live({ "viewer.context_lines": 0 });
    await sized(":not(.split)", 200).waitFor();
    await near(kept, at);
    // So it is from the whole file, far from a change.
    await press("z");
    await sized(":not(.split)", 2000).waitFor();
    await press("End");
    for (let i = 0; i < 9; i++) await press("ArrowUp");
    await active("z.js", 1991);
    was = await stands(2000);
    await press("z");
    await active("z.js", 2000);
    await near(2000, was);
    for (const review_id of [alone, listed]) agent("withdraw", { review_id });

    // A page that starts in the launcher offers reviews once it has its settings,
    // also when a change during the first read has started another.
    await live({ "launcher.sort": "title", "launcher.flagged_only": false });
    const extra = ["G", "H"].map((name) => submit(`Choice ${name}`));
    extra.push(submit("Choice I", { mode: "non_blocking" }));
    const held = [];
    await page.route("**/owner/find_settings", async (route) => {
      if (route.request().postDataJSON().keys?.includes("launcher.sort")) held.push(route);
      else await route.continue();
    });
    // The time limits of a read run out only when the test says so.
    const limits = await page.addInitScript(() => {
      const start = window.setTimeout;
      const held = {};
      window.setTimeout = (run, ms, ...rest) => {
        if (ms !== 3000 && ms !== 30_000) return start(run, ms, ...rest);
        held[ms] = run;
        return 0;
      };
      window.runOut = (ms) => held[ms]();
    });
    const runOut = (ms) => page.evaluate((ms) => window.runOut(ms), ms);
    const until = async (count) => {
      for (const end = Date.now() + 5000; held.length < count; await page.waitForTimeout(20))
        assert.ok(Date.now() < end, `${held.length} of ${count} reads`);
    };
    const start = async (url) => {
      // The page before this one can still be trying again.
      await page.goto("about:blank");
      held.length = 0;
      await page.goto(url);
      await until(1);
    };
    // Answer a read or let it fail, or let the page cancel it, and wait until the page knows.
    const settle = async (route, how, act = () => route[how]()) => {
      const over = page.waitForEvent(how === "abort" ? "requestfailed" : "requestfinished", {
        predicate: (r) => r === route.request(),
      });
      await act();
      await over;
      await page.evaluate(
        () => new Promise((done) => requestAnimationFrame(() => setTimeout(done))),
      );
    };
    // A change starts a newer read, which cancels the one under way.
    const overtake = (values) =>
      settle(held[0], "abort", async () => {
        set(values);
        await until(2);
      });
    const field = page.getByLabel("Search reviews and repositories");
    const offers = async () => {
      await field.fill("choice");
      await field.press("Enter");
      return find(".launcher .queue :is(.entry, select, button)").count();
    };
    const repository = find(".repos strong").getByText("choices", { exact: true });
    const home = new URL("/", first.url).href;
    const notice = find(".messages > div").filter({ hasText: "settings are in use" });
    // Nothing is said about an overtaken read, and the newer one counts, also
    // when the page had gone on without the older one.
    for (const [late, mode] of [
      [false, "non_blocking"],
      [true, "blocking"],
    ]) {
      await start(home);
      await find(".queue").getByText("Loading reviews…").waitFor();
      assert.equal(await offers(), 0);
      if (late) await runOut(3000);
      await overtake({ "launcher.mode": mode, "launcher.show_resolved": false });
      if (!late) assert.equal(await offers(), 0);
      assert.equal(await notice.count(), late ? 1 : 0);
      await held[1].continue();
      await find(".launcher .entry").first().waitFor();
      await notice.waitFor({ state: "detached" });
      assert.equal(await field.inputValue(), "choice");
      await field.fill("");
      const titles = mode === "blocking" ? ["Choice G", "Choice H"] : ["Choice I"];
      await shows(launcher, ["title", mode, "false", "false", titles]);
    }
    // Repositories wait where they would be under the reviews, and not beside them.
    await start(home);
    await repository.waitFor();
    await page.setViewportSize({ width: 900, height: 677 });
    await repository.waitFor({ state: "hidden" });
    await held[0].continue();
    await repository.waitFor();
    await page.setViewportSize({ width: 1024, height: 677 });
    // Without an answer it uses the defaults and says so, until a later read succeeds.
    const defaults = ["newest", "any", "false", "false", ["Choice I", "Choice H", "Choice G"]];
    const unread = find(".queue[aria-busy=false]").getByText("The reviews could not be read.");
    const yours = ["title", "blocking", "false", "false", ["Choice G", "Choice H"]];
    for (const lack of ["late", "lost", "failed"]) {
      const inbox = Promise.withResolvers();
      const next = Promise.withResolvers();
      let reads = 0;
      if (lack === "late")
        await page.route(/\/owner\/inbox/, async (route) => {
          if (!reads++) {
            await inbox.promise;
            return route.abort();
          }
          await next.promise;
          await route.continue();
        });
      await start(home);
      if (lack === "failed") await settle(held[0], "abort");
      else await runOut(3000);
      if (lack === "late") {
        // Without the reviews there is none to count, whatever the settings are.
        await notice.waitFor();
        await find(".queue[aria-busy=true]").getByText("Loading reviews…").waitFor();
        inbox.resolve();
        await unread.waitFor();
        next.resolve();
      }
      await shows(launcher, defaults);
      await notice.getByText(/^Default settings are in use/).waitFor();
      await repository.waitFor();
      if (lack === "late") {
        // Its answer still counts, so the daemon is not asked again meanwhile.
        // The next poll starts after the one before it could have done that.
        await page.waitForRequest((r) => r.url().endsWith("/owner/events"));
        assert.equal(held.length, 1);
      } else {
        if (lack === "lost") await settle(held[0], "abort", () => runOut(30_000));
        await until(2);
      }
      if (lack === "failed") {
        // The next try is left alone too, also when the daemon tells of something else.
        set({ "viewer.tab_width": 3 });
        await find(".messages").getByText("changed Tab width").waitFor();
        await page.waitForTimeout(50);
        assert.equal(held.length, 2);
      }
      await held.at(-1).continue();
      await shows(launcher, yours);
      await notice.waitFor({ state: "detached" });
    }
    // A review being opened waits for the newer read as well. When that one fails
    // there is one message, although two reads had been started.
    for (const [how, change] of [
      ["abort", { "viewer.open_summary": "always" }],
      ["continue", { "launcher.sort": "oldest" }],
    ]) {
      await start(extra[0].url);
      await overtake(change);
      assert.equal(await find(".code .row, .document").count(), 0);
      await settle(held[1], how);
      await find(".code .row, .document").first().waitFor();
      assert.equal(await find(".summary").count(), how === "continue" ? 1 : 0);
      const failures = find(".messages > div").filter({ hasText: "Failed to fetch" });
      assert.equal(await failures.count(), how === "continue" ? 0 : 1);
    }
    // A page that had its settings keeps them.
    set({ "launcher.sort": "title" });
    await until(3);
    await settle(held[2], "abort");
    await notice.getByText(/^Earlier settings are in use/).waitFor();
    await limits.dispose();
    await page.unroute("**/owner/find_settings");
    await page.unroute(/\/owner\/inbox/);
    // A browser that is not paired, or no longer, is told so once. It loads nothing.
    const pairing = await page.evaluate(() => localStorage.getItem("rvw.browser"));
    for (const session of ["", "revoked"]) {
      await page.evaluate((session) => localStorage.setItem("rvw.browser", session), session);
      await page.goto("about:blank");
      await page.goto(home);
      await find(".messages").getByText("Run rvw open --browser").first().waitFor();
      await unread.waitFor();
      await page.waitForTimeout(50);
      assert.equal(await find(".messages > div").count(), 1);
    }
    await page.evaluate((session) => localStorage.setItem("rvw.browser", session), pairing);
    for (const { review_id } of extra) agent("withdraw", { review_id });
  } finally {
    await page.unroute(checks);
    await page.setViewportSize(size);
    // A key without a value goes back to its default.
    for (const [layer, all] of Object.entries(keys))
      if (all.size)
        config(
          [...all].map((key) => ({ key })),
          layer,
        );
  }
}
