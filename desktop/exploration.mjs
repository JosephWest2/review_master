import assert from "node:assert/strict";
import { execFile, execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { reviewComparison } from "./comparison.mjs";
import { changeAndRead } from "./installation.mjs";
import { comparison, routesApply, setLayout } from "./responses.mjs";
import { exampleIndex } from "./scip.mjs";

async function confirmSelection(page, side, expected) {
  await page.getByRole("button", { name: side, exact: true }).click();
  await page.locator('.picker [title="refs/heads/main"]').waitFor();
  const selected = page.locator(".picker .chosen");
  assert.equal(await selected.getAttribute("title"), expected);
  assert.match(await selected.textContent(), /●/);
  await page.keyboard.press("Enter");
  await page.locator(".picker").waitFor({ state: "hidden" });
  assert.ok(await page.locator(".code").evaluate((el) => el === document.activeElement));
}

async function branchMenus(page, repo, env) {
  const prefix = "topic/" + "long-name-".repeat(7);
  const refs = Array.from({ length: 16 }, (_, i) => `create refs/heads/${prefix}${i} HEAD\n`);
  execFileSync("git", ["update-ref", "--stdin"], { cwd: repo, env, input: refs.join("") });
  const field = page.getByLabel("Search branches, tags or commits");
  const list = page.locator(".picker .choices");
  for (const name of ["At", "Compare with"]) {
    await page.getByRole("button", { name, exact: true }).click();
    await list.getByTitle(`refs/heads/${prefix}0`).waitFor();
    const fits = () => list.evaluate((el) => el.scrollWidth === el.clientWidth);
    assert.ok(await fits());
    assert.ok(
      await list.evaluate((el) => {
        const rows = Array.from(el.querySelectorAll("button"), (b) => b.getBoundingClientRect());
        return rows.every((row, i) => !i || row.top >= rows[i - 1].bottom);
      }),
    );
    // A name on one line makes a row of about two lines at most.
    const row = await list.locator("button").first().boundingBox();
    assert.ok(row.height < 36, `a row takes ${row.height} px`);
    for (let i = 0; i < 14; i++) await field.press("ArrowDown");
    assert.ok(await list.evaluate((el) => el.scrollTop > 0));
    await field.fill("topic/");
    assert.equal(await list.evaluate((el) => el.scrollTop), 0);
    // Wheel scrolling is independent of the keyboard cursor. At the
    // boundary an arrow must expose the row Enter will select.
    const chosen = list.locator(".chosen");
    const visible = () =>
      chosen.evaluate((row) => {
        const box = row.getBoundingClientRect();
        const view = row.parentElement.getBoundingClientRect();
        return box.top >= view.top - 1 && box.bottom <= view.bottom + 1;
      });
    await list.evaluate((el) => {
      el.scrollTop = el.scrollHeight;
    });
    assert.equal(await visible(), false);
    await field.press("ArrowUp");
    assert.equal(await chosen.getAttribute("title"), `refs/heads/${prefix}0`);
    assert.ok(await visible());
    for (let i = 1; i < refs.length; i++) await field.press("ArrowDown");
    await list.evaluate((el) => {
      el.scrollTop = 0;
    });
    assert.equal(await visible(), false);
    await field.press("ArrowDown");
    // The last row sends the text itself to Git.
    assert.equal(await chosen.getAttribute("title"), "topic/");
    assert.ok(await visible());
    await field.fill("other/" + "x".repeat(90));
    assert.ok(await fits());
    await field.fill("topic/");
    await list.evaluate((el) => {
      el.scrollTop = el.scrollHeight;
    });
    const other = name === "At" ? "Compare with" : "At";
    await page.getByRole("button", { name: other, exact: true }).click();
    await list.getByTitle(`refs/heads/${prefix}0`).waitFor();
    assert.equal(await list.evaluate((el) => el.scrollTop), 0);
    assert.ok(await field.evaluate((el) => document.activeElement === el));
    await page.keyboard.press("Escape");
    await list.waitFor({ state: "hidden" });
  }
  // The last alphabetical branch normally falls below the fold.
  const compare = page.getByRole("button", { name: "Compare with", exact: true });
  const last = list.getByTitle(`refs/heads/${prefix}9`, { exact: true });
  await compare.click();
  await last.click();
  await comparison(page)
    .filter({ hasText: `${prefix}9` })
    .waitFor();
  await compare.click();
  // The chosen branch is listed before the others arrive.
  await list.getByTitle(`refs/heads/${prefix}0`).waitFor();
  assert.match(await last.textContent(), /●/);
  assert.ok(
    await list.getByTitle("None", { exact: true }).evaluate((el) => el.matches(":first-child")),
  );
  for (const query of ["", "topic/"]) {
    await field.fill(query);
    assert.ok(await last.evaluate((el) => el.matches(".chosen")));
    assert.ok(
      await last.evaluate((el) => {
        const row = el.getBoundingClientRect();
        const bounds = el.parentElement.getBoundingClientRect();
        return row.top >= bounds.top && row.bottom <= bounds.bottom;
      }),
    );
  }
  // None reappears above the checked branch. The branch fits, but the
  // two rows together are taller than this list.
  await last.evaluate((el) => {
    el.parentElement.style.maxHeight = `${el.offsetHeight + 5}px`;
  });
  await field.fill("");
  assert.ok(
    await last.evaluate((el) => {
      const box = el.parentElement.getBoundingClientRect();
      const row = el.getBoundingClientRect();
      return row.top >= box.top - 1 && row.bottom <= box.bottom + 1;
    }),
  );
  await list.getByTitle("None", { exact: true }).click();
  await compare.filter({ hasText: "None" }).waitFor();
  const viewport = page.viewportSize();
  if (viewport) {
    await compare.click();
    await last.waitFor();
    // An open menu stays in a window that gets smaller.
    await page.setViewportSize({ width: 640, height: 260 });
    const menu = await page.locator(".picker:not(.leaving)").boundingBox();
    assert.ok(menu.x + menu.width <= 640 && menu.y + menu.height <= 260, JSON.stringify(menu));
    // The row for Enter differs from the one under the pointer.
    const marks = () =>
      list
        .locator("button")
        .evaluateAll((rows) => rows.filter((row) => getComputedStyle(row).boxShadow !== "none"));
    assert.equal((await marks()).length, 1);
    for (let i = 0; i < 4; i++) await field.press("ArrowDown");
    assert.ok(
      await list
        .locator(".chosen")
        .evaluate((el) => el.getBoundingClientRect().bottom <= innerHeight),
    );
    await field.press("Escape");
    await page.setViewportSize(viewport);
  }
}

export async function testEditor(page, root, env, run, repo, path) {
  // Each setting has one notice, so several of them fill the list.
  const others = ["max_projects=9", "max_commits=6", "memory_mb=8193", "timeout_minutes=61"];
  const launch = join(env.HOME, "launch");
  async function opened(expected) {
    const until = Date.now() + 3000;
    while (readFileSync(launch, "utf8") !== expected && Date.now() < until) {
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
    assert.equal(readFileSync(launch, "utf8"), expected);
  }
  const button = page.getByRole("button", { name: "Open in editor" });
  const opening = page.waitForRequest((r) => r.url().endsWith("/owner/open_editor"));
  await button.click();
  const request = await opening;
  assert.equal(request.method(), "POST");
  await opened(join(repo, path));
  const command = [join(root, "open"), "{path}:{line}"];
  run("config", "set", `editor.command=${JSON.stringify(command)}`);
  try {
    await page.locator(".code .source").filter({ hasText: "new value" }).first().hover();
    await page.keyboard.press("o");
    await opened(`${join(repo, path)}:3`);
    await page.getByText(/^Opening .* in open$/).waitFor();
    // A command that fails leads to Settings, where a found editor is one choice.
    writeFileSync(join(root, "code"), '#!/bin/sh\nprintf "%s" "$*" > "$HOME/launch"\n', {
      mode: 0o700,
    });
    run("config", "set", `editor.command=${JSON.stringify(["sh", "-c", "exit 3"])}`);
    await page.keyboard.press("o");
    const failed = (status) =>
      page
        .locator(".messages > div")
        .filter({ hasText: `sh did not open ${path.split("/").at(-1)} (${status}).` });
    await failed("exit status: 3").waitFor();
    await page.getByRole("button", { name: "Choose an editor" }).click();
    const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
    const field = dialog.getByRole("group", { name: "Editor command", exact: true });
    const choice = field.getByRole("combobox");
    assert.equal(await choice.inputValue(), "Typed command");
    assert.equal(await field.getByRole("textbox").count(), 3);
    // The choice counts for the next key, even if it takes a while to save.
    const save = Promise.withResolvers();
    const hold = async (route) => {
      await save.promise;
      await route.continue();
    };
    await page.route("**/owner/change_settings", hold, { times: 1 });
    await routesApply(page);
    await choice.selectOption("VS Code");
    await field.getByRole("textbox").first().waitFor({ state: "detached" });
    await dialog.getByRole("button", { name: /Close/ }).click();
    await dialog.waitFor({ state: "detached" });
    await page.locator(".code .source").filter({ hasText: "new value" }).first().hover();
    await page.keyboard.press("o");
    // What it waits for takes the place of the short message.
    const waits = page.getByText(/^Opening .* once the settings are saved…$/);
    await waits.waitFor();
    save.resolve();
    await page.getByText(/^Opening .* in VS Code$/).waitFor();
    await waits.waitFor({ state: "detached" });
    await opened(`--goto ${join(repo, path)}:3`);
    // Opening again does not hide an earlier failure.
    const shell = (script) =>
      run("config", "set", `editor.command=${JSON.stringify(["sh", "-c", script])}`);
    shell('for i in $(seq 500); do [ -e "$HOME/fail" ] && break; sleep 0.02; done; exit 13');
    await page.keyboard.press("o");
    await page.getByText(/^Opening .* in sh$/).waitFor();
    shell("exit 0");
    const again = page.waitForRequest("**/owner/open_editor");
    await page.keyboard.press("o");
    await again;
    writeFileSync(join(env.HOME, "fail"), "");
    await failed("exit status: 13").waitFor();
    // A new message shows even when the notices are scrolled away from it.
    for (const other of others) run("config", "set", `index.${other}`);
    shell("exit 4");
    await page.locator(".messages > div").filter({ hasText: "exit 4" }).waitFor();
    await page.locator(".messages").evaluate((el) => {
      el.scrollTop = el.scrollHeight;
      if (!el.scrollTop) throw Error("The notices do not scroll");
    });
    await page.keyboard.press("o");
    await failed("exit status: 4").waitFor();
    assert.ok(
      await failed("exit status: 4").evaluate((el) => {
        const box = el.parentElement.getBoundingClientRect();
        const row = el.getBoundingClientRect();
        return row.top >= box.top && row.bottom <= box.bottom;
      }),
    );
    for (const status of ["exit status: 13", "exit status: 4"])
      await failed(status).getByRole("button", { name: "Dismiss" }).click();
  } finally {
    run("config", "unset", "editor.command");
    for (const other of others) run("config", "unset", `index.${other.split("=")[0]}`);
  }
  // The live file can disappear after the snapshot was captured. Its new
  // name on disk is not a file the page can open from that snapshot.
  const moved = "after-capture.txt";
  renameSync(join(repo, path), join(repo, moved));
  try {
    const status = await page.evaluate(
      async (input) => {
        window.dispatchEvent(new Event("focus"));
        const { owner } = await import("/session.js");
        return (await owner("open_editor", input)).status;
      },
      { ...request.postDataJSON(), path: moved },
    );
    assert.equal(status, 400);
    await page.locator('[aria-label="Open in editor"]:disabled[title*="regular file"]').waitFor();
  } finally {
    renameSync(join(repo, moved), join(repo, path));
  }
}

export async function explorationPush(page, repo, agent, listens) {
  const line = page.locator(".code .source").filter({ hasText: "second line" }).first();
  await line.dblclick({ position: { x: 8, y: 8 } });
  await page.keyboard.press("p");
  const push = page.getByRole("checkbox", { name: "Push" });
  assert.equal(await push.isChecked(), true);
  await listens(
    page,
    [
      ["--watch-session", "nobody"],
      ["--repo", ".."],
    ],
    ["--repo", repo],
  );
  await page.locator(".blurb textarea").press("Control+Enter");
  await page.getByText("You · Push").waitFor();
  const { events } = agent("wait", { repo, until: "push" });
  const thread = events.at(-1).thread;
  assert.equal(thread.original.quote, "second");
  const { lines, columns, commit, content_id } = thread.original.source;
  assert.deepEqual(lines, [2, 2]);
  assert.deepEqual(columns, [1, 6]);
  assert.equal(commit, null);
  assert.match(content_id, /^[0-9a-f]{40,64}$/);
  agent("reply", { thread_id: thread.id, claim: true, body: "From the saved file" });
  await page.locator(".reply .markdown").filter({ hasText: "From the saved file" }).waitFor();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await page.keyboard.press("t");
  const row = page.getByRole("option").filter({ hasText: "second" });
  await row.filter({ hasText: "Answered" }).click();
  await page
    .locator(".reply")
    .filter({ hasText: "Answer" })
    .filter({ hasText: "From the saved file" })
    .waitFor();
  await page.keyboard.press("Escape");
}

// Enter in Find a file before its list is there, which is held back here.
async function earlyEnter(page, tree) {
  const press = (key) => page.keyboard.press(key);
  const field = page.getByRole("combobox", { name: "Find a file" });
  const options = page.getByRole("listbox", { name: "Matching files" }).getByRole("option");
  const hint = page.locator(".finder .hint");
  const enter = async (query, then) => {
    const files = Promise.withResolvers();
    const hold = async (route) => {
      const lost = route.request().postDataJSON().names && (await files.promise);
      // The window can be closed by now, and its request with it.
      await (lost ? route.abort() : route.continue()).catch(() => {});
    };
    await page.route(tree, hold);
    await routesApply(page);
    try {
      await press("Control+p");
      await field.fill(query);
      await press("Enter");
      await hint.filter({ hasText: "Loading" }).waitFor();
      await then(files.resolve);
    } finally {
      files.resolve();
      await page.unroute(tree, hold);
    }
  };
  const opens = async (text) => {
    await page.locator(".code .source").filter({ hasText: text }).first().waitFor();
    assert.equal(await field.count(), 0);
  };
  const leaves = async () => {
    await press("Escape");
    await field.waitFor({ state: "detached" });
  };
  await enter("peek", async (release) => {
    await leaves();
    release();
  });
  await enter("peek", async (release) => {
    release(true);
    await hint.filter({ hasNotText: "Loading" }).waitFor();
    await leaves();
  });
  await enter("peek", async (release) => {
    await field.fill("pee");
    release();
    // A match opens in the same turn as it is listed, so the window would be gone.
    await options.first().waitFor();
    assert.ok(await field.isVisible());
    await leaves();
  });
  // The list stays with its snapshot, and needs no other request.
  const asked = [];
  const ask = (r) => r.url().endsWith("/owner/file_tree") && asked.push(r.postDataJSON());
  page.on("request", ask);
  await press("Control+p");
  await field.fill("labels");
  await press("Enter");
  await opens("new value");
  assert.deepEqual(
    asked.filter((r) => r.names),
    [],
  );
  page.off("request", ask);
  await page.reload();
  await page.locator(".code .source").first().waitFor();
  await enter("peek", async (release) => {
    release();
    await opens("function twice");
  });
}

// Without a grammar the text comes first. Its colours leave the place and the
// selection alone.
export async function lateColours(page, root, env, rvw, pair) {
  const repo = join(root, "late-colours");
  mkdirSync(repo);
  execFileSync("git", ["init", "-q"], { cwd: repo, env });
  const ruby = Array.from({ length: 300 }, (_, i) => `def area_${i}; end\n`);
  writeFileSync(join(repo, "late.rb"), ruby.join(""));
  const rows = "**/owner/file_rows";
  const colours = Array.from({ length: 3 }, () => Promise.withResolvers());
  let asked = 0;
  const hold = async (route) => {
    const input = route.request().postDataJSON();
    if (!input.colour) return route.continue();
    const n = input.offset ? 3 : Math.min(asked, 2);
    asked++;
    // The first answer has no colours, as when the helper could not start. The
    // second says that they come soon.
    if (n < 2) {
      await colours[0].promise;
      const response = await route.fetch({ postData: { ...input, colour: false } });
      return route.fulfill({ response, json: { ...(await response.json()), colouring: n > 0 } });
    }
    await colours[n - 1].promise;
    if (n === 2) return route.continue();
    const response = await route.fetch();
    const page = await response.json();
    page.head.syntax.limit = "Timeout";
    await route.fulfill({ response, json: page });
  };
  await page.route(rows, hold);
  execFileSync(rvw, ["late.rb"], { cwd: repo, env });
  await pair();
  await page.locator("#row-0 .source").filter({ hasText: "def area_0" }).waitFor();
  await page.evaluate(() => {
    const later = window.setTimeout;
    window.setTimeout = (run, ms, ...rest) => {
      if (ms !== 5000) return later(run, ms, ...rest);
      window.tryAgain = run;
    };
  });
  colours[0].resolve();
  await page.waitForFunction(() => window.tryAgain);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowRight");
  const code = page.locator(".code");
  const state = () =>
    code.evaluate((el) => [
      el.scrollTop,
      [...(CSS.highlights.get("selection") ?? [])].map(String).join(),
    ]);
  const arrive = async (name, gate) => {
    const before = await state();
    assert.equal(before[1], name);
    gate.resolve();
    await page.locator(".source .t-function").filter({ hasText: name }).first().waitFor();
    assert.deepEqual(await state(), before);
  };
  assert.equal(await page.locator(".source [class^=t-]").count(), 0);
  assert.equal(asked, 1);
  await page.evaluate(() => window.tryAgain());
  await arrive("area_1", colours[1]);
  // The next page gets its colours after the first.
  await code.evaluate((el) => {
    el.scrollTop = 2000;
  });
  await page
    .locator(".source")
    .filter({ hasText: "def area_110" })
    .dblclick({ position: { x: 50, y: 8 } });
  await arrive("area_110", colours[2]);
  await page.getByText("Colors incomplete: Timeout").waitFor();
  await page.unroute(rows, hold);
}

export async function exploration(page, root, env, rvw, pair, { agent, path, listens }, phase) {
  const repo = join(root, "thread-test");
  const run = (...args) => execFileSync(rvw, args, { cwd: repo, env, encoding: "utf8" });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const press = (key) => page.keyboard.press(key);
  const source = (text) => page.locator(".code .source").filter({ hasText: text }).first();
  const row = (name) => page.locator(`.file[data-path="${name}"]`);
  const button = (name) => page.getByRole("button", { name, exact: true });
  const dirty = join(repo, "nested", "untracked.txt");
  mkdirSync(join(repo, "nested"));
  writeFileSync(dirty, "Changed on disk\nsecond line\n");
  run(".");
  await pair();
  await page.waitForURL((url) => url.hash.startsWith("#explore="));
  await source("new value").waitFor();
  assert.equal(await button("Summary").count(), 0);
  assert.equal(await button("Respond").count(), 0);
  await explorationPush(page, repo, agent, listens);
  await button("Settings").click();
  await page.getByRole("combobox", { name: "Code font", exact: true }).waitFor();
  assert.equal(await page.locator(".reviewPolicy").count(), 0);
  await press("Escape");
  await branchMenus(page, repo, env);
  await button("Compare with").click();
  const picker = page.getByLabel("Search branches, tags or commits");
  await picker.fill("HEAD~1");
  await picker.press("Enter");
  await source("old column").waitFor();
  await confirmSelection(page, "Compare with", "HEAD~1");
  const post = async (text, body) => {
    await source(text).hover();
    await press("c");
    const field = page.locator(".blurb textarea");
    await field.fill(body);
    await field.press("Control+Enter");
    await field.waitFor({ state: "detached" });
  };
  await post("old column", "Explore base");
  await post("new value", "Explore head");
  const threads = agent("list", { repo, open_threads: true }).threads.filter(
    (t) => !t.review && !t.comments[0].push,
  );
  assert.equal(threads.length, 2);
  for (const t of threads) {
    const side = t.comments[0].body.split(" ")[1];
    assert.equal(t.original.data.side, side);
    assert.equal(t.original.data.path, path);
    assert.match(t.original.data.content_id, /^[0-9a-f]{40,64}$/);
    assert.equal(t.original.quote.startsWith(side === "base" ? "old column" : "new value"), true);
  }
  // A later reply has its own author. The state still names the session that set it.
  const thread_id = threads.find((t) => t.original.data.side === "head").id;
  await page.locator('.code .marker[aria-label*="Explore head"]').click();
  run("reply", thread_id, "--state", "resolved", "--session", "fixer");
  const state = page.locator(".threadState");
  await state.getByText("resolved", { exact: true }).waitFor();
  agent("reply", { thread_id, body: "Thanks for checking" });
  await page.locator(".reply").filter({ hasText: "Thanks for checking" }).waitFor();
  assert.match(await state.textContent(), /by agent fixer/);
  await button("Reopen").click();
  await state.getByText("open", { exact: true }).waitFor();
  assert.doesNotMatch(await state.textContent(), /by agent/);
  await press("Escape");
  await press("d");
  await source("old column").waitFor({ state: "hidden" });
  await press("d");
  await source("old column").waitFor();
  phase("exploration search");
  await press("Control+Shift+f");
  const search = page.getByLabel("Search in all files", { exact: true });
  await search.fill("new value");
  await page.locator(".results button").filter({ hasText: "new value" }).first().waitFor();
  // Deliver Enter in the same turn as the last edit, before the search debounce.
  const immediateSearch = (query, cancel = false) =>
    search.evaluate(
      (input, { query, cancel }) => {
        input.focus();
        input.value = query;
        input.dispatchEvent(new Event("input", { bubbles: true }));
        const key = (key) =>
          input.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
        key("Enter");
        if (cancel) key("Escape");
      },
      { query, cancel },
    );
  await immediateSearch("Changed on disk");
  await page.locator(".row.active").filter({ hasText: "Changed on disk" }).waitFor();
  await immediateSearch("new value", true);
  await search.waitFor({ state: "hidden" });
  assert.equal(await page.locator(".locationHeader").filter({ hasText: "Searching…" }).count(), 0);
  await press("Control+Shift+f");
  await search.fill("second line");
  await page.locator(".results button").nth(1).waitFor();
  await source("Changed on disk").waitFor();
  // The folder of the open file comes before the files above it in the tree.
  await press("F8");
  await page.locator(".row.active").filter({ hasText: "second line" }).waitFor();
  assert.equal(await source("Changed on disk").count(), 1);
  await press("F8");
  await source("new value").waitFor();
  await press("Shift+F8");
  await source("Changed on disk").waitFor();
  await press("F8");
  await source("new value").waitFor();
  await button("Close locations").click();
  await earlyEnter(page, "**/owner/file_tree");
  await press("Control+p");
  const field = page.getByRole("combobox", { name: "Find a file" });
  const options = page.getByRole("listbox", { name: "Matching files" }).getByRole("option");
  // The field names the row that Enter opens, and only that row is selected.
  const active = async (path, position) => {
    assert.equal(await field.evaluate((el) => el.ariaActiveDescendantElement?.title), path);
    assert.deepEqual(
      await options.evaluateAll((rows) =>
        rows.flatMap((row, i) => (row.ariaSelected === "true" ? [i] : [])),
      ),
      [position],
    );
  };
  // An id names one element, so it cannot hold a space.
  const rowId = () => field.getAttribute("aria-activedescendant");
  await field.fill("labels");
  // The files can arrive after the text on a slow machine.
  await options.filter({ hasText: "labels" }).first().waitFor();
  await active(path, 0);
  assert.doesNotMatch(await rowId(), /\s/);
  await field.fill("untr nested");
  await page.locator(".finder .chosen mark").filter({ hasText: "untr" }).waitFor();
  await active("nested/untracked.txt", 0);
  await field.fill("se");
  await options.nth(5).waitFor();
  const next = await options.nth(1).getAttribute("title");
  await press("ArrowDown");
  await active(next, 1);
  // A press on a row that is released elsewhere leaves the keyboard in the field.
  await options.first().hover();
  await page.mouse.down();
  await field.hover();
  await page.mouse.up();
  assert.ok(await field.evaluate((el) => el === document.activeElement));
  await press("ArrowUp");
  await press("ArrowDown");
  await active(next, 1);
  const list = await field.getAttribute("aria-controls");
  // A list that scrolls ignores the keyboard, so Tab must not stop on it.
  const size = page.viewportSize();
  await page.setViewportSize({ ...size, height: 300 });
  await page.waitForFunction(() => {
    const list = document.querySelector(".finder");
    return list.scrollHeight > list.clientHeight;
  });
  await press("Tab");
  assert.equal(await page.locator(".finder:focus, .finder :focus").count(), 0);
  await page.setViewportSize(size);
  await field.fill("untr nested");
  await press("Enter");
  await source("Changed on disk").waitFor();
  // Two windows can be in the page while one fades.
  await press("Control+p");
  assert.notEqual(await field.getAttribute("aria-controls"), list);
  await press("Escape");
  await field.waitFor({ state: "detached" });
  await page.locator(".filter").click();
  await page.getByLabel("Include", { exact: true }).fill("other, nested/");
  await page.getByLabel("Contains", { exact: true }).fill("second line");
  await page.getByLabel("Changed only", { exact: true }).click();
  await page.locator(".filter b").filter({ hasText: "3" }).waitFor();
  await row("nested/untracked.txt").waitFor();
  assert.equal(await row(path).count(), 0);
  await page.getByLabel("Exclude", { exact: true }).fill("un*.{md,txt}");
  await row("nested/untracked.txt").waitFor({ state: "hidden" });
  await button("Clear").click();
  await page.locator(".filter").click();
  await row(path).click();
  await source("new value").waitFor();
  await press("Control+f");
  const find = page.getByLabel("Search in the file", { exact: true });
  await find.fill("label 75");
  await page.locator(".findBar").getByText("0 / 1").waitFor();
  const hasMarks = () =>
    page
      .locator(".marks .findMarks")
      .evaluate((canvas) =>
        canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data.some(Boolean),
      );
  assert.equal(await hasMarks(), true);
  await find.press("Enter");
  await page.locator(".row.active").filter({ hasText: "label 75" }).waitFor();
  await press("Escape");
  // Absolute scrollTop depends on whether wrapped rows above the viewport
  // have been measured yet. Compare the same line within the viewport.
  const position = (line = source("label 75")) =>
    line.evaluate(
      (node) =>
        node.getBoundingClientRect().top - node.closest(".code").getBoundingClientRect().top,
    );
  await page.waitForFunction(() => !document.querySelector(".findBar"));
  assert.equal(await hasMarks(), false);
  await page.evaluate(
    () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
  );
  const before = await position();
  assert.ok(before > 0);
  await page.locator(".waiting button").first().click();
  await button("Summary").waitFor();
  await source("label 75").waitFor();
  const activeLine = () => page.locator(".code .row.active").textContent();
  assert.match(await activeLine(), /label 75/);
  await button("Back to repository").click();
  await button("Summary").waitFor({ state: "hidden" });
  await source("label 75").waitFor();
  assert.match(await activeLine(), /label 75/);
  assert.ok(
    Math.abs((await position()) - before) <= 1,
    `Line moved from ${before} to ${await position()}`,
  );
  assert.equal(
    await page.locator(".code").evaluate((node) => document.activeElement === node),
    true,
  );
  phase("exploration scroll position");
  // In unified view the 1,000 removed lines precede their replacements.
  // A jump just into the replacements leaves a deletion at the top.
  await row("selection-changes.txt").click();
  await source("row 1").waitFor();
  const jump = async (side, line) => {
    await press("Control+g");
    await page.getByLabel("Line side").selectOption(side);
    await page.getByLabel("Line number").fill(String(line));
    await press("Enter");
    await page.locator(`.row.active[aria-label*="${side} line ${line},"]`).waitFor();
  };
  await jump("head", 104);
  const target = page.locator(".code .row.active").filter({ hasText: "head 104" });
  const top = await position(target);
  assert.ok(top > 0);
  for (const state of ["hidden", "visible"]) {
    await press("d");
    await page.locator(".viewButton").waitFor({ state });
    await comparison(page).waitFor();
    assert.ok(Math.abs((await position(target)) - top) <= 1);
  }
  // Even an entire viewport of deletions has a place in the head.
  await jump("base", 600);
  await press("d");
  await page.locator(".viewButton").waitFor({ state: "hidden" });
  await page.locator(".code .row.active").filter({ hasText: "head 101" }).waitFor();
  await press("d");
  await page.locator(".viewButton").waitFor();
  await comparison(page).waitFor();
  // Both comparisons are enabled, but the old base has 350 extra lines.
  // Its first visible deletion has no corresponding row in the new base.
  await row("selection-offset.txt").click();
  await source("stable 1").waitFor();
  const compare = async (ref) => {
    await button("Compare with").click();
    await picker.fill(ref);
    await picker.press("Enter");
    await page
      .locator(".banner")
      .filter({ hasText: "Unchanged in this comparison" })
      .waitFor({
        state: ref === "HEAD" ? "visible" : "hidden",
      });
    await page.locator(".code .source").first().waitFor();
  };
  for (const layout of ["Unified", "Split"]) {
    await setLayout(page, layout);
    const pane = page.locator(layout === "Split" ? ".code.split" : ".code:not(.split)");
    await pane.locator(".source").first().waitFor();
    await page.locator(".code").focus();
    await jump("head", 304);
    const current = page.locator(".code .row.active").filter({ hasText: "stable 304" });
    const offset = await position(current);
    assert.ok(offset > 0);
    for (const ref of ["HEAD", "HEAD~1"]) {
      await compare(ref);
      assert.match(await activeLine(), /stable 304/);
      assert.ok(Math.abs((await position(current)) - offset) <= 1, `${layout} switched to ${ref}`);
    }
    // Scroll back to the deletion without targeting anything in the viewport.
    const scroll = await pane.evaluate((node) => node.scrollTop);
    await jump("head", 410);
    await pane.evaluate((node, top) => {
      node.scrollTop = top;
    }, scroll);
    await pane.locator(".row.active").waitFor({ state: "detached" });
    const firstHead = source(/^stable 301$/);
    const before = await position(firstHead);
    assert.ok(before > 0);
    await compare("HEAD");
    assert.ok(Math.abs((await position(firstHead)) - before) <= 1, layout);
    await compare("HEAD~1");
    if (layout === "Split") {
      // The left cell at head line 410 is base line 760 in this comparison only.
      await jump("head", 410);
      await press("ArrowLeft");
      const active = pane.locator(".row.active");
      // Reflow with the same base keeps the left cell as the target.
      await press("y");
      await page.locator(".code.wrap .row.active").waitFor();
      assert.equal(await active.getAttribute("data-active"), "base");
      await press("y");
      await page.locator(".code:not(.wrap) .row.active").waitFor();
      const top = await position(active);
      await compare("HEAD");
      assert.match(await activeLine(), /stable 410/);
      assert.equal(await active.getAttribute("data-active"), "head");
      assert.ok(Math.abs((await position(active)) - top) <= 1);
    }
  }
  await setLayout(page, "Unified");
  await row(path).click();
  await source("new value").waitFor();
  phase("exploration working tree");
  await page.locator(".startList").click();
  await page.locator('input[name="lines"]').fill("3");
  await page.locator("dialog").getByText("Add item", { exact: true }).click();
  await page.locator(".reading .items").getByText(path, { exact: true }).first().waitFor();
  writeFileSync(join(repo, "extra.txt"), "automatic update");
  await row("extra.txt").waitFor({ timeout: 12000 });
  const git = (...args) => execFileSync("git", args, { cwd: repo, env, encoding: "utf8" }).trim();
  const reading = button("At");
  const capturedHead = git("rev-parse", "HEAD").slice(0, 8);
  const atTip = (text) => page.locator(`[aria-label="At"][aria-description*="${text}"]`);
  // The file on screen stays at the captured checkout until Reload.
  git("switch", "-q", "--detach", "HEAD~1");
  await button("Reload").waitFor({ timeout: 12000 });
  await source("new value").waitFor();
  await reading.hover();
  await atTip("has moved").waitFor();
  assert.ok((await reading.getAttribute("aria-description")).includes(capturedHead));
  assert.match(await button("Open in editor").getAttribute("aria-description"), /may differ/);
  // Reload waits for a place that Back is still loading.
  await row("extra.txt").click();
  await source("automatic update").waitFor();
  writeFileSync(join(repo, "extra.txt"), "changed again");
  await button("Reload").waitFor({ timeout: 12000 });
  const loads = "**/owner/get_exploration";
  const landed = Promise.withResolvers();
  await page.route(loads, (route) => landed.promise.then(() => route.continue()), { times: 1 });
  const asked = page.waitForRequest(loads);
  await page.keyboard.press("Alt+ArrowLeft");
  await asked;
  await button("Reload").click();
  await button("Reloading…").waitFor();
  landed.resolve();
  await source("old column").waitFor();
  git("switch", "-q", "main");
  run(`${path}:3`, "--at", "HEAD", "--compare", "HEAD~1");
  await pair();
  await source("new value").waitFor();
  await source("old column").waitFor();
  const against = button("Compare with");
  const border = (el) => el.evaluate((b) => parseFloat(getComputedStyle(b).borderLeftWidth));
  assert.ok((await border(reading)) > (await border(against)));
  for (const [el, ref, role] of [
    [reading, "HEAD", "Reading (new side)"],
    [against, "HEAD~1", "Compared against (old side)"],
  ]) {
    if (el === reading) await el.hover();
    else await el.focus();
    const summary = execFileSync("git", ["show", "-s", "--format=%cs · %s", ref], {
      cwd: repo,
      env,
      encoding: "utf8",
    }).trim();
    await page.waitForFunction(
      ([role, summary]) =>
        [...document.querySelectorAll(".selector")].some((b) => {
          const tip = getComputedStyle(b, "::after").content;
          return tip.includes(role) && tip.includes(summary) && b.ariaDescription.includes(summary);
        }),
      [role, summary],
    );
    assert.equal(
      (await el.getAttribute("aria-description")).includes("checked out"),
      el === reading,
    );
  }
  // The tip goes back to the picker under the pointer when the focus leaves.
  await reading.hover();
  await against.focus();
  await page.locator(".selector[aria-label=At]:not([data-tip])").waitFor();
  await page.locator(".code").focus();
  await page.locator(".selector[aria-label=At][data-tip]").waitFor();
  const editor = button("Open in editor");
  assert.match(await editor.getAttribute("aria-description"), /reading a snapshot/);
  // Keyboard focus looks different from the outline of the side being read.
  await page.locator(".code").hover();
  await reading.focus();
  await page.keyboard.press("Tab");
  const alike = await page.evaluate(() => {
    const root = document.documentElement;
    const { theme } = root.dataset;
    const style = (name) => getComputedStyle(document.querySelector(`[aria-label="${name}"]`));
    const schemes = [
      "One Dark",
      "GitHub Dark",
      "Dracula",
      "Nord",
      "GitHub Light",
      "Solarized Light",
    ];
    const same = schemes.filter((scheme) => {
      root.dataset.theme = scheme;
      return style("Compare with").outlineColor === style("At").borderLeftColor;
    });
    root.dataset.theme = theme;
    return same;
  });
  assert.deepEqual(alike, []);
  // One tip shows, and the focused picker has it again after the pointer.
  const onlyTip = (name) =>
    page.waitForFunction((name) => {
      const tips = [...document.querySelectorAll(".selector, .editorTip")].filter(
        (el) => !["none", "normal"].includes(getComputedStyle(el, "::after").content),
      );
      return tips.length === 1 && tips[0].ariaLabel === name;
    }, name);
  await reading.hover();
  await onlyTip("At");
  await page.locator(".code").hover();
  await onlyTip("Compare with");
  await editor.hover();
  await onlyTip("Open in editor");
  // Hover must check HEAD again even if the same picker still has focus.
  await against.hover();
  await reading.focus();
  await atTip("checked out").waitFor();
  git("switch", "-q", "--detach", "HEAD~1");
  await reading.hover();
  await atTip("Update labels")
    .and(page.locator(':not([aria-description*="checked out"])'))
    .waitFor();
  assert.ok((await reading.getAttribute("aria-description")).includes(capturedHead));
  git("switch", "-q", "main");
  writeFileSync(join(repo, path), "new working contents\n");
  await testEditor(page, root, env, run, repo, path);
  const fill = () => reading.evaluate((b) => getComputedStyle(b).backgroundColor);
  await against.hover();
  const idle = await fill();
  await reading.hover();
  const hovered = await fill();
  assert.notEqual(hovered, idle);
  await page.mouse.down();
  const pressed = await fill();
  await page.mouse.up();
  assert.notEqual(pressed, hovered);
  await picker.waitFor();
  assert.ok(![idle, hovered].includes(await fill()));
  assert.ok((await border(reading)) > (await border(against)));
  await picker.fill("HEAD~1");
  await picker.press("Enter");
  await source("new value").waitFor({ state: "hidden" });
  await source("old column").waitFor();
  await confirmSelection(page, "At", "HEAD~1");
  phase("exploration review comparison");
  await reviewComparison(page, repo, agent, path);
  phase("exploration reference names");
  const base = git("rev-parse", "HEAD~1");
  git("branch", "shared");
  const original = agent("submit", {
    repo,
    head: "shared",
    base,
    title: "Read branch before tag",
    mode: "non_blocking",
    items: [{ path }],
  });
  execFileSync("git", ["update-ref", "--stdin"], {
    cwd: repo,
    env,
    input: `create refs/tags/shared HEAD~1\ncreate refs/tags/${base} HEAD\n`,
  });
  await page.goto(original.url);
  await source("new value").waitFor();
  await confirmSelection(page, "At", "refs/heads/shared");
  await confirmSelection(page, "Compare with", base);
  assert.equal(await button("Submitted").count(), 0);
  agent("withdraw", { review_id: original.review_id });

  // A new submission now resolves the same shorthand to the tag.
  const tagged = agent("submit", {
    repo,
    head: "shared",
    title: "Read tagged version",
    mode: "non_blocking",
    items: [{ path }],
  });
  await page.goto(tagged.url);
  await source("old column").waitFor();
  await confirmSelection(page, "At", "refs/tags/shared");
  await button("At").click();
  await page.locator('.picker [title="refs/heads/shared"]').click();
  await source("new value").waitFor();
  await confirmSelection(page, "At", "refs/heads/shared");
  // Pressing Enter on plain text uses Git's resolution even when another
  // ref with the same label has already arrived.
  for (const [input, expected] of [
    ["shared", "refs/tags/shared"],
    [base, base],
  ]) {
    await button("Compare with").click();
    await page.locator('.picker [title="refs/heads/main"]').waitFor();
    await picker.fill(input);
    await picker.press("Enter");
    await comparison(page)
      .filter({ hasText: input.slice(0, 8) })
      .waitFor();
    // Without the code there is nothing to give the focus back to.
    await source("old column").waitFor();
    await confirmSelection(page, "Compare with", expected);
  }
  agent("withdraw", { review_id: tagged.review_id });

  // The checked tag matches the filter. Git resolves the typed spelling
  // to a different commit on the branch.
  git("tag", "release", "HEAD~1");
  git("branch", "Release", "HEAD");
  // Keep exact spelling on case-insensitive filesystems as well.
  git("pack-refs", "--all");
  git("branch", "a-switch-new", "HEAD");
  const changing = agent("submit", {
    repo,
    head: "release",
    title: "Release branches",
    mode: "non_blocking",
    items: [{ path }],
  });
  await page.goto(changing.url);
  await source("old column").waitFor();
  await button("At").click();
  await picker.fill("Release");
  await page.locator('.picker [title="refs/heads/Release"]').waitFor();
  await picker.press("Enter");
  await source("new value").waitFor();
  await confirmSelection(page, "At", "refs/heads/Release");

  // Deliver the first menu's refs after choosing a newly created branch
  // in the second menu. The older list has only the partial match.
  const captured = Promise.withResolvers();
  const release = Promise.withResolvers();
  const finished = Promise.withResolvers();
  let caught = false;
  // The tip of a picker asks for refs too, when the pointer rests on it.
  const hold = async (route) => {
    if (caught || route.request().postDataJSON().details) return route.continue();
    caught = true;
    try {
      const response = await route.fetch();
      captured.resolve();
      await release.promise;
      await route.fulfill({ response });
    } finally {
      finished.resolve();
    }
  };
  await page.route("**/owner/refs", hold);
  try {
    await button("At").click();
    await captured.promise;
    git("branch", "switch-new", "HEAD~1");
    await button("Compare with").click();
    await picker.fill("switch-new");
    await page.locator('.picker [title="refs/heads/switch-new"]').waitFor();
    assert.equal(
      await page.locator(".picker .chosen").getAttribute("title"),
      "refs/heads/switch-new",
    );
  } finally {
    release.resolve();
  }
  await finished.promise;
  await page.unroute("**/owner/refs", hold);
  await page.evaluate(
    () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
  );
  await picker.press("Enter");
  await source("old column").waitFor();
  await confirmSelection(page, "Compare with", "refs/heads/switch-new");
  agent("withdraw", { review_id: changing.review_id });

  // The repository link, an incoming revision and a held answer all
  // share the same small header. Visible text must stay in its button.
  const viewport = page.viewportSize();
  const label = "Approve after addressing minor concerns";
  async function openPending(title) {
    const pending = agent("submit", {
      repo,
      head: "HEAD",
      title,
      mode: "blocking",
      options: [
        { id: "ok", label },
        { id: "other", label: "Seen" },
      ],
      items: [{ path }],
    });
    run(".");
    await pair();
    await page.locator(".waiting button").filter({ hasText: title }).click();
    return pending;
  }
  const pending = await openPending("Check the compact header");
  const back = button("Back to repository");
  await back.waitFor();
  agent("revise", { review_id: pending.review_id, head: "HEAD", notes: "Second pass" });
  const newer = page.locator(".top .link").filter({ hasText: "newer revision 2" });
  await newer.waitFor();
  // Keep the held answer itself legible alongside both navigation links.
  await page.setViewportSize({ width: 620, height: 740 });
  await button("Respond").click();
  await page.locator("dialog .option").filter({ hasText: "Seen" }).click();
  await page.locator("dialog button[type=submit]").click();
  const seen = page.locator(".top .heldLabel");
  await seen.waitFor();
  for (const width of [640, 320, 620]) {
    await page.setViewportSize({ width, height: 740 });
    assert.ok(
      await seen.evaluate((label) => {
        const rect = label.getBoundingClientRect();
        const bar = label.closest(".top");
        const undo = bar.querySelector(".hold button").getBoundingClientRect();
        return (
          label.clientWidth > 0 &&
          label.scrollWidth <= label.clientWidth &&
          bar.scrollWidth === bar.clientWidth &&
          undo.bottom <= bar.getBoundingClientRect().bottom + 1 &&
          label.contains(document.elementFromPoint(rect.right - 5, rect.top + rect.height / 2))
        );
      }),
    );
  }
  await page.locator(".top .hold button").click();
  await seen.waitFor({ state: "detached" });
  const number = await newer.evaluate((link) => {
    const range = document.createRange();
    range.selectNodeContents(link.lastChild);
    const rect = range.getBoundingClientRect();
    return { x: rect.right - 2, y: rect.top + rect.height / 2 };
  });
  assert.ok(
    await back.evaluate(
      (el) => getComputedStyle(el).overflowX !== "visible" || el.scrollWidth <= el.clientWidth,
    ),
  );
  await page.mouse.click(number.x, number.y);
  await newer.waitFor({ state: "hidden" });
  await button("Respond").click();
  await page.locator("dialog .option").filter({ hasText: label }).click();
  await page.locator("dialog button[type=submit]").click();
  const header = page.locator(".top");
  const title = page.locator(".toolbar h1");
  await header.locator(".hold button").waitFor();
  await header.locator(".answerDivider").waitFor();
  for (const width of [620, 640]) {
    await page.setViewportSize({ width, height: 740 });
    assert.ok(
      await header.evaluate((bar) => {
        const undo = bar.querySelector(".hold button");
        return bar.scrollWidth === bar.clientWidth && undo.scrollWidth <= undo.clientWidth;
      }),
    );
    assert.ok(
      await title.evaluate((name) => {
        const rect = name.getBoundingClientRect();
        return (
          name.clientWidth > 0 &&
          name.scrollWidth <= name.clientWidth &&
          name.contains(document.elementFromPoint(rect.right - 1, rect.top + rect.height / 2))
        );
      }),
    );
  }
  // The hold still belongs to revision 2 after the reader moves on to 3.
  await page.setViewportSize({ width: 768, height: 740 });
  agent("revise", { review_id: pending.review_id, head: "HEAD", notes: "Third pass" });
  const latest = header.locator(".link").filter({ hasText: "newer revision 3" });
  await latest.click();
  await latest.waitFor({ state: "hidden" });
  const held = header.locator(".hold .cut");
  assert.equal(await held.textContent(), label + " · Revision 2");
  assert.ok(
    await held.evaluate((text) => {
      const range = document.createRange();
      range.selectNodeContents(text.lastChild);
      const rect = range.getBoundingClientRect();
      return text.contains(document.elementFromPoint(rect.right - 2, rect.top + rect.height / 2));
    }),
  );
  agent("withdraw", { review_id: pending.review_id });
  await page.goto(pending.url);
  await header.getByText("Unsent", { exact: true }).waitFor();
  assert.equal(await header.locator(".answerDivider").count(), 0);

  // A long delivered answer shares the unwrapped header with both links.
  run("config", "set", "review.undo_ms=0");
  try {
    await page.setViewportSize({ width: 916, height: 740 });
    const saved = await openPending("Check the delivered answer");
    await back.waitFor();
    agent("revise", { review_id: saved.review_id, head: "HEAD", notes: "Another revision" });
    await newer.waitFor();
    await page.keyboard.press("r");
    await page.keyboard.press("1");
    await page.locator("dialog button[type=submit]").click();
    await header.locator(".response").filter({ hasText: label }).waitFor();
    assert.ok(await title.evaluate((name) => name.clientWidth > 32));
    assert.equal(await page.locator(".launcher").count(), 0);
    await back.waitFor();
    await newer.waitFor();
    assert.ok(
      await header.evaluate(
        (bar) =>
          bar.scrollWidth <= bar.clientWidth + 1 && bar.querySelector(".response").clientWidth > 52,
      ),
    );
  } finally {
    run("config", "unset", "review.undo_ms");
  }
  await page.setViewportSize(viewport);
  assert.deepEqual(errors, []);
}

// Only a Git filter could tell whether the file changed, and it is not run.
export async function filteredFiles(page, root, env, rvw, pair) {
  const repo = join(root, "filtered");
  mkdirSync(repo);
  const git = (...args) => execFileSync("git", args, { cwd: repo, env });
  git("init", "-q");
  git("config", "filter.nb.clean", "sed s/OUT.*//");
  writeFileSync(join(repo, ".gitattributes"), "*.nb filter=nb\n");
  writeFileSync(join(repo, "a.nb"), "limit = 1\nOUT x\n");
  git("add", ".");
  git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "one");
  writeFileSync(join(repo, "a.nb"), "limit = 9\nOUT x\n");
  execFileSync(rvw, ["a.nb", "--compare", "HEAD"], { cwd: repo, env });
  await pair();
  const hint = page.locator(".hint").filter({ hasText: "Filtered files may have changed" });
  await hint.waitFor();
  assert.equal(await hint.getAttribute("title"), "a.nb");
  await page.getByText("May have changed. Only its Git filter or encoding could tell").waitFor();
  assert.equal(await page.getByText(/RawFilter|MaybeChanged|Unchanged in/).count(), 0);
}

// With more files than fit one page, the explorer reads a folder when it is opened.
export async function largeExplorer(page, root, env, rvw, pair) {
  const repo = join(root, "large");
  const git = (...args) => execFileSync("git", args, { cwd: repo, env });
  const put = (path, text) => writeFileSync(join(repo, path), text);
  for (const folder of ["fill", "alone/in/here", "other", "whole"])
    mkdirSync(join(repo, folder), { recursive: true });
  for (let i = 0; i < 4100; i++) put(`fill/${i}.txt`, "");
  for (const path of ["alone/in/here/deep.txt", "alone/in/here/next.txt", "other/gone.txt"])
    put(path, "first\n");
  const whole = ["whole/a.txt", "whole/b.txt"];
  for (const path of whole) put(path, "first\n");
  put("other/kept.txt", "needle\n");
  put("README.md", "# Large\n");
  git("init", "-q");
  git("add", ".");
  git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "one");
  for (const path of ["alone/in/here/deep.txt", ...whole]) put(path, "second\n");
  rmSync(join(repo, "other/gone.txt"));
  let names = 0;
  const lists = async (response) => {
    if (!response.url().endsWith("/owner/file_tree")) return;
    const text = await response.text().catch(() => "");
    names += text.split("fill/").length - 1;
  };
  page.on("response", lists);
  execFileSync(rvw, ["other/kept.txt", "--compare", "HEAD"], { cwd: repo, env });
  await pair();
  const row = (path) => page.locator(`.tree .file[data-path="${path}"]`);
  // The open file is there, with the folder it is in and what was deleted beside it.
  await row("other/kept.txt").and(page.locator(".current")).waitFor();
  await row("other/gone.txt").and(page.locator('[data-status="Deleted"]')).waitFor();
  // A folder says how much changed in it. One that has only another shows both.
  const alone = row("alone/in/here");
  assert.match(await alone.textContent(), /^\s*alone\/in\/here\s*1\s*$/);
  assert.equal(await row("alone/in/here/deep.txt").count(), 0);
  // Files count as read in a folder that was never opened, also when j reached them.
  const config = (setting) => execFileSync(rvw, ["config", "set", setting], { env });
  const ticked = (path) => row(path).getByLabel("Read", { exact: true });
  const counted = (n) =>
    page.locator(".readFiles").getByLabel(`${n} read`, { exact: true }).waitFor();
  const shown = (path) => page.locator(`.code[aria-label="${path}"]`).waitFor();
  await counted("0 of 4");
  // Turned off while a folder on the way is still being read, that opens nothing.
  const list = Promise.withResolvers();
  const inside = (request) =>
    request.url().endsWith("/owner/file_tree") && !!request.postDataJSON().folders;
  const hold = (route) =>
    inside(route.request()) ? list.promise.then(() => route.continue()) : route.fallback();
  await page.route("**/owner/file_tree", hold);
  await routesApply(page);
  const asked = page.waitForRequest(inside);
  await page.locator(".code").focus();
  await page.keyboard.press("j");
  await asked;
  await shown(whole[0]);
  await changeAndRead(page, { "explorer.follow": false }, () => config("explorer.follow=false"));
  list.resolve();
  await (await (await asked).response()).finished();
  await page.unroute("**/owner/file_tree", hold);
  await page.evaluate(() => new Promise(requestAnimationFrame));
  assert.equal(await row("whole").getAttribute("aria-expanded"), "false");
  await page.keyboard.press("x");
  await counted("1 of 4");
  assert.equal(await ticked("whole").count(), 0, "one of two is not all");
  await page.keyboard.press("j");
  await shown(whole[1]);
  await page.keyboard.press("x");
  await ticked("whole").waitFor();
  await counted("2 of 4");
  // An edit there takes the mark back.
  put(whole[0], "third\n");
  await ticked("whole").waitFor({ state: "detached", timeout: 12000 });
  await counted("1 of 4");
  await page.keyboard.press("k");
  await shown(whole[0]);
  await page.keyboard.press("x");
  await ticked("whole").waitFor();
  for (const _ of "12") await page.keyboard.press("k");
  await shown("alone/in/here/deep.txt");
  await page.keyboard.press("x");
  await ticked("alone/in/here").waitFor();
  // Only a folder without other files is hidden, or the one of the open file.
  await page.keyboard.press("j");
  await shown("other/gone.txt");
  await page.getByRole("button", { name: "Hide read files" }).click();
  await row("whole").waitFor({ state: "detached" });
  await counted("3 of 4");
  assert.equal(await alone.getAttribute("aria-expanded"), "false");
  await page.getByRole("button", { name: "Show read files" }).click();
  assert.equal(await row("whole").getAttribute("aria-expanded"), "false");
  await row("whole").click();
  for (const path of ["whole", ...whole]) await ticked(path).waitFor();
  // The other order holds for what is read by folder too.
  const top = () =>
    page
      .locator('.tree .file[aria-level="2"]')
      .evaluateAll((all) => all.map((f) => f.dataset.path));
  const folders = ["alone/in/here", "fill", "other", "whole"];
  assert.deepEqual(await top(), ["README.md", ...folders]);
  config("explorer.order=folders_first");
  await page.waitForFunction(
    () =>
      [...document.querySelectorAll('.tree .file[aria-level="2"]')].at(-1)?.dataset.path ===
      "README.md",
  );
  assert.deepEqual(await top(), [...folders, "README.md"]);
  for (const setting of ["explorer.order", "explorer.follow"])
    execFileSync(rvw, ["config", "unset", setting], { env });
  await alone.click();
  await row("alone/in/here/deep.txt").and(page.locator('[data-status="Modified"]')).waitFor();
  // It stays open when files come and go on disk.
  put("alone/in/here/new.txt", "");
  await row("alone/in/here/new.txt").waitFor({ timeout: 12000 });
  await row("alone/in/here/next.txt").waitFor();
  assert.equal(names, 0, "files of a folder that nobody opened were sent");
  // Another file opens the folders above it.
  await page.keyboard.press("Control+p");
  await page.getByRole("combobox", { name: "Find a file" }).fill("fill/77.txt");
  await page.keyboard.press("Enter");
  await row("fill/77.txt").and(page.locator(".current")).waitFor();
  // A search in the filter asks for the files that it found.
  await page.locator(".cap .filter").click();
  await page.getByLabel("Contains", { exact: true }).fill("needle");
  await row("other/kept.txt").waitFor();
  await page
    .locator(".files .hint")
    .filter({ hasText: /^\s*1\/4108 files\s*$/ })
    .waitFor();
  assert.equal(await page.locator('.tree .file[data-path$=".txt"]').count(), 1);
  await page.locator(".filters").getByRole("button", { name: "Clear" }).click();
  await row("fill/77.txt").waitFor();
  await page.locator(".cap .filter").click();
  page.off("response", lists);
}

// With very many files the page has the first one before the daemon has listed them.
export async function firstFile(page, root, env, rvw, pair) {
  const repo = join(root, "huge");
  mkdirSync(repo);
  const git = (input, ...args) =>
    execFileSync("git", args, { cwd: repo, env, input, encoding: "utf8" }).trim();
  const launch = join(env.HOME, "launch");
  // It goes on after the browser was opened.
  const open = async (path = "a.js") => {
    rmSync(launch, { force: true });
    const ended = new Promise((done) =>
      execFile(rvw, [path], { cwd: repo, env }, (error, _, stderr) =>
        done({ code: error?.code ?? 0, stderr }),
      ),
    );
    while (!statSync(launch, { throwIfNoEntry: false })?.size) await page.waitForTimeout(20);
    await pair();
    return { ended };
  };
  git("", "init", "-q");
  // None of these is on disk, as in a sparse checkout.
  const blob = git("text\n", "hash-object", "-w", "--stdin");
  const names = Array.from({ length: 60_001 }, (_, i) => `many/${i}`);
  git(names.map((n) => `100644 ${blob}\t${n}\n`).join(""), "update-index", "--index-info");
  git(`${names.join("\n")}\n`, "update-index", "--skip-worktree", "--stdin");
  const file = join(repo, "a.js");
  const text = 'import { helper } from "./lib.js";\nhelper();\n';
  writeFileSync(file, text);
  writeFileSync(join(repo, "lib.js"), "export function helper() {}\n");
  writeFileSync(join(repo, "README.md"), "[The library](lib.js)\n");
  git("", "add", "a.js", "lib.js", "README.md");
  const row = (path) => page.locator(`.tree .file[data-path="${path}"]`);
  const code = page.locator('.code[aria-label="a.js"] .row').nth(1);
  const field = page.locator(".blurb textarea");
  // Holds back one kind of answer, here the news that all files are listed.
  const holds = async (name, only = () => true) => {
    const gate = Promise.withResolvers();
    const url = `**/owner/${name}`;
    const wait = async (route) => {
      if (only(route.request().postDataJSON())) await gate.promise;
      await route.continue().catch(() => {});
    };
    await page.route(url, wait);
    return async () => {
      gate.resolve();
      await page.unroute(url, wait);
    };
  };
  let listed = await holds("explore");
  const { ended } = await open();
  await code.waitFor();
  const start = page.url();
  await page.locator(".files .late").waitFor();
  assert.equal(await row("a.js").count(), 0, "one file looks like all");
  // What a name means depends on the others.
  await code.getByText("helper").hover();
  await page.locator(".signature").filter({ hasText: "lib.js" }).waitFor({ timeout: 20000 });
  await page.mouse.move(0, 0);
  // Who looks for another one waits for the list.
  await page.keyboard.press("Control+p");
  await page.getByRole("combobox", { name: "Find a file" }).fill("many/59999");
  await page.getByRole("option", { name: "many/59999" }).waitFor({ timeout: 20000 });
  await page.keyboard.press("Escape");
  assert.equal((await ended).code, 0);
  // The list comes beside a comment. The page goes on when that is closed.
  await code.hover();
  await page.keyboard.press("c");
  await field.fill("Why here?");
  await listed();
  await row("a.js").waitFor();
  assert.equal(await field.inputValue(), "Why here?");
  assert.equal(page.url(), start);
  assert.equal(await page.locator(".banner").count(), 0, "nothing changed on disk");
  const saved = Promise.withResolvers();
  let answers = false;
  const post = async (route) => {
    if (answers) return route.continue();
    await route.fetch();
    saved.resolve();
  };
  await page.route("**/owner/comment", post);
  await field.press("Control+Enter");
  await page.getByRole("status").filter({ hasText: "Saving when all files" }).waitFor();
  assert.equal(await field.inputValue(), "Why here?");
  // The page never hears that it was saved. After a reload it is there once.
  await saved.promise;
  answers = true;
  const again = page.waitForResponse("**/owner/comment");
  await page.reload();
  await again;
  await page.unroute("**/owner/comment", post);
  await page.waitForURL((url) => url.href !== start);
  await page.locator(".code .marker").waitFor();
  await page.keyboard.press("t");
  await page.locator(".feedbackMenu").getByText("Feedback · 1", { exact: true }).waitFor();
  await page.keyboard.press("Escape");
  // A link that was followed is not lost when the page goes on.
  listed = await holds("explore");
  const rows = await holds("file_rows", ({ path }) => path === "lib.js");
  await (await open("README.md")).ended;
  await page.locator(".md-link").click();
  await listed();
  await row("lib.js").waitFor();
  await rows();
  await page.locator('.code[aria-label="lib.js"] .row').waitFor();
  // A file that goes away in that time stays on screen, as it would later.
  listed = await holds("explore");
  const { ended: gone } = await open();
  await code.waitFor();
  rmSync(file);
  await gone;
  await listed();
  await page.getByRole("button", { name: "Reload", exact: true }).waitFor({ timeout: 12000 });
  await code.waitFor();
  writeFileSync(file, text);
  // The page and the command say what is wrong with the others.
  git(`100644 ${blob} 1\tconflict\n`, "update-index", "--index-info");
  const failed = await open();
  await code.waitFor();
  const wrong = "unmerged index entry conflict";
  await page.locator(".banner").filter({ hasText: wrong }).waitFor();
  const { code: status, stderr } = await failed.ended;
  assert.ok(status > 0 && stderr.includes(wrong), stderr);
  git("", "update-index", "--force-remove", "conflict");
  await row("a.js").waitFor({ timeout: 12000 });
  await page.locator(".banner").waitFor({ state: "detached" });
}

// The commit has the tree that the index was built for.
export async function indexAfterCommit(page, root, env, rvw, pair) {
  const repo = join(root, "committed");
  mkdirSync(repo);
  const git = (...args) => execFileSync("git", args, { cwd: repo, env });
  const user = ["-c", "user.name=Test", "-c", "user.email=test@example.invalid"];
  const commit = () => {
    git("add", ".");
    git(...user, "commit", "-qm", "example");
  };
  git("init", "-q");
  writeFileSync(join(repo, ".gitignore"), "*.scip\n");
  writeFileSync(join(repo, "a.ts"), "one();\n");
  commit();
  writeFileSync(join(repo, "a.ts"), "two();\n");
  writeFileSync(join(repo, "a.scip"), exampleIndex("a.ts"));
  execFileSync(rvw, ["index", "attach", "WORKTREE", "a.scip"], { cwd: repo, env });
  execFileSync(rvw, ["a.ts"], { cwd: repo, env });
  await pair();
  const footer = page.locator("footer");
  await footer.getByRole("button", { name: "Indexes · SCIP" }).waitFor();
  const shown = page.url();
  await page.evaluate(() => {
    window.stayed = true;
  });
  commit();
  await page.waitForURL((url) => url.href !== shown);
  await page.locator(".source").filter({ hasText: "two()" }).first().waitFor();
  await footer.getByRole("button", { name: "Indexes · SCIP" }).waitFor();
  assert.ok(await page.evaluate(() => window.stayed));
}
