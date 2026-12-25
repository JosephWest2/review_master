// The MVP walkthrough in issue #1. Run with make acceptance.
import assert from "node:assert/strict";
import { execFile, execFileSync, spawnSync } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { promisify } from "node:util";
import { gzipSync } from "node:zlib";
import { flags, installation, motion, saved } from "./installation.mjs";
import { point } from "./navigation.mjs";
import { liveBody } from "./responses.mjs";

const computeDoc = "Adds the configured offset to the value.";

function sample(repo, env) {
  mkdirSync(join(repo, "samples"), { recursive: true });
  const git = (...args) =>
    execFileSync(
      "git",
      ["-c", "user.name=Example", "-c", "user.email=test@example.invalid", ...args],
      { cwd: repo, env, encoding: "utf8" },
    ).trim();
  const put = (path, body) => writeFileSync(join(repo, path), body);
  const commit = (offset) => {
    put(
      "lib.ts",
      `/** ${computeDoc} */\nexport function compute(value: number) {\n  return value + ${offset};\n}\n`,
    );
    git("add", ".");
    git("commit", "-qm", `Offset by ${offset}`);
    return git("rev-parse", "HEAD");
  };
  git("init", "-q", "-b", "main");
  const base = commit(1);
  put("main.ts", 'import * as math from "./lib";\nexport const total = math.compute(10);\n');
  put("audit.ts", "export const logTotals = true;\n");
  put("example.ts", "export const expected = 13;\n");
  for (let i = 1; i <= 16; i++) put(`samples/${i}.ts`, `export const input = ${i};\n`);
  const head = commit(2);
  assert.equal(git("diff", "--name-only", base, head).split("\n").length, 20);
  return { repo, base, head, commit };
}

function clients(root, env, cli, rvw) {
  // Gemini CLI detection needs an executable. No client should run.
  writeFileSync(join(root, "gemini"), '#!/bin/sh\n: > "$HOME/launched"\nexit 1\n', {
    mode: 0o700,
  });
  const configs = [
    join(env.CLAUDE_CONFIG_DIR, ".claude.json"),
    join(env.GEMINI_CLI_HOME, ".gemini/settings.json"),
    join(env.HOME, ".gemini/config/mcp_config.json"),
  ];
  for (const path of configs) {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, "{}");
  }
  const toml = join(env.CODEX_HOME, "config.toml");
  writeFileSync(toml, "");
  assert.equal(cli("install").match(/Added/g)?.length, 4);
  assert.ok(!existsSync(join(env.HOME, "launched")));
  const codex = readFileSync(toml, "utf8");
  assert.match(codex, /\[mcp_servers.review_master\]/);
  const servers = configs.map((path) => JSON.parse(readFileSync(path)).mcpServers.review_master);
  assert.ok(codex.includes(servers[0].command) && codex.includes('args = ["mcp"]'));
  for (const server of servers) {
    assert.equal(realpathSync(server.command), rvw);
    assert.deepEqual(server.args, ["mcp"]);
    assert.equal(server.env.HOME, env.HOME);
    assert.equal(server.env.RVW_PORT, "0");
  }
  return servers[0];
}

function submitMcp(server, env, submission) {
  const call = {
    jsonrpc: "2.0",
    id: 1,
    method: "tools/call",
    params: {
      name: "submit_review",
      arguments: submission,
      _meta: {
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
      },
    },
  };
  const reply = JSON.parse(
    execFileSync(server.command, server.args, {
      env: { ...env, ...server.env },
      cwd: submission.repo,
      timeout: 15000,
      input: `${JSON.stringify(call)}\n`,
    }),
  );
  assert.equal(reply.id, call.id);
  assert.equal(reply.result?.isError, false, JSON.stringify(reply));
  return reply.result.structuredContent;
}

// What is next names the calls of one interface. The rest is the same on both.
function facts({ next, ...reply }) {
  assert.match(next, /will answer this review/);
  return reply;
}

async function comment(page, line, body) {
  await page.locator(".code .source").filter({ hasText: line }).hover();
  await page.keyboard.press("c");
  const box = page.getByRole("textbox", { name: "Comment", exact: true });
  await box.fill(body);
  await box.press("Control+Enter");
  await box.waitFor({ state: "detached" });
  await page.locator(".code .marker.comment").waitFor();
}

test("Install, review and explore in one paired desktop window", async (t) => {
  const { root, env, prefix, executablePath, rvw } = installation();
  const command = join(prefix, "bin/rvw");
  const options = { env, cwd: root, encoding: "utf8", timeout: 20000 };
  const cli = (...args) => execFileSync(command, args, options);
  const agent = (name, body) =>
    JSON.parse(
      execFileSync(command, [name, "--json", "--input", "-"], {
        ...options,
        input: JSON.stringify(body),
      }),
    );
  let app;
  t.after(async () => {
    try {
      await app?.close();
    } finally {
      try {
        if (existsSync(command)) cli("stop");
      } finally {
        rmSync(root, { recursive: true, force: true });
      }
    }
  });

  // 1. Exercise the documented install command, including on a clean checkout.
  // Only the build has access to the toolchain and its caches.
  execFileSync(process.env.RVW_TEST_MAKE || "make", ["desktop-install", `PREFIX=${prefix}`], {
    stdio: "inherit",
    env: {
      ...env,
      RUSTC_WRAPPER: "",
      RUSTUP_HOME: process.env.RUSTUP_HOME || join(process.env.HOME, ".rustup"),
      CARGO_HOME: process.env.CARGO_HOME || join(process.env.HOME, ".cargo"),
      CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS,
    },
  });
  assert.equal(realpathSync(command), rvw);
  const { _electron } = await import("playwright-core");
  const git = execFileSync("/bin/sh", ["-c", "command -v git"], { env, encoding: "utf8" }).trim();
  symlinkSync(git, join(root, "git"));
  env.PATH = `${root}:${prefix}/bin`;
  env.GIT_CONFIG_NOSYSTEM = "1";
  env.RVW_SESSION = "author";
  const server = clients(root, env, cli, rvw);
  app = await _electron.launch({
    executablePath,
    args: flags,
    env,
    chromiumSandbox: true,
    timeout: 20000,
  });
  const page = await app.firstWindow({ timeout: 15000 });
  page.setDefaultTimeout(10000);
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  const find = (selector) => page.locator(selector);
  const button = (name) => page.getByRole("button", { name, exact: true });
  await find(".launcher").waitFor();
  await motion(page);
  assert.equal(app.windows().length, 1);
  assert.equal(JSON.parse(cli("sessions")).length, 1);
  assert.ok((await app.evaluate(({ app }) => app.getPath("userData"))).startsWith(root));

  // 2–3. A retry with the same session and key must return the very same receipt.
  const { repo, base, head, commit } = sample(join(root, "review"), env);
  options.cwd = repo;
  const items = [
    { id: "call", path: "main.ts", section: "Value → total" },
    {
      id: "offset",
      path: "lib.ts",
      lines: [[3, 3]],
      section: "Value → total",
      note: "Check the **offset**.\n\nCompare with the sample.",
    },
    { id: "expected", path: "example.ts", section: "A worked example" },
  ];
  const submission = {
    repo,
    base,
    head,
    items,
    mode: "blocking",
    key: "offset",
    title: "Update the total",
    options: [
      { id: "adjust", label: "Request changes" },
      { id: "ready", label: "Approve" },
    ],
  };
  const receipt = agent("submit", submission);
  const { review_id } = receipt;
  assert.match(review_id, /^rv_[a-f0-9]+$/);
  assert.equal(receipt.stats.files, 20);
  assert.equal(receipt.url, `${new URL(page.url()).origin}/r/${review_id}`);
  assert.deepEqual(
    receipt.items.map((item) => item.url),
    items.map((item) => `${receipt.url}/${item.id}`),
  );
  assert.ok(
    receipt.warnings.some((w) => w.code === "unlisted_changes" && w.paths.includes("audit.ts")),
  );
  assert.deepEqual(facts(submitMcp(server, env, submission)), facts(receipt));

  // 4. Hand the actual item link to a second launch and read in the original window.
  const link = receipt.items.find((i) => i.id === "offset").url;
  await promisify(execFile)(executablePath, [...flags, link], options);
  await page.waitForURL(link);
  await find('.reading .item.current[data-item="offset"]').waitFor();
  assert.deepEqual(await find(".reading h3").allTextContents(), [
    "Value → total",
    "A worked example",
  ]);
  assert.deepEqual(
    await find(".itemLink .cut:first-child").allTextContents(),
    items.map((i) => i.path),
  );
  await find('.file.current[data-path="lib.ts"] [aria-label="On reading list"]').waitFor();
  const omitted = find('.file[data-path="audit.ts"][data-status=Added]');
  await omitted.waitFor();
  assert.equal(await omitted.locator('[aria-label="On reading list"]').count(), 0);
  await find(".note.expanded").getByText("Compare with the sample.").waitFor();
  await button("Collapse").click();
  const line = "  return value + 2;";
  for (const layout of ["Unified", "Split", "Unified"]) {
    await button(layout).click();
    const code = find(layout === "Split" ? ".code.split" : ".code:not(.split)");
    await code.locator(".base .source").filter({ hasText: "return value + 1;" }).waitFor();
    await code
      .locator(".head.range .source")
      .filter({ hasText: line.trim() })
      .locator(".t-keyword")
      .waitFor();
  }
  const item = (id) => find(`.reading [data-item="${id}"]`);
  const check = (id) => item(id).getByRole("checkbox").click();
  const progress = async (n) => {
    await find(".reading .progress").getByText(`${n}/3 read`, { exact: true }).waitFor();
    await saved(() => agent("status", { review_id }).review.items.read, n);
  };
  await check("offset");
  await progress(1);
  await button("Hide read items").click();
  await item("offset").waitFor({ state: "detached" });
  await item("call").waitFor();
  await button("Show read items").click();
  await item("offset").locator("input:checked").waitFor();

  // 5. Read the plain comment from the feedback stream and reply to that thread.
  const question = "Should the offset be three?";
  const [wait] = await Promise.all([
    promisify(execFile)(command, ["wait", review_id, "--json"], options),
    comment(page, line.trim(), question),
  ]);
  const feedback = JSON.parse(wait.stdout);
  const thread = feedback.events.find((e) => e.type === "thread.created").thread;
  assert.equal(thread.comments[0].body, question);
  assert.ok(!("intent" in thread) && !("intent" in thread.comments[0]));
  const { data, quote } = thread.anchor;
  assert.deepEqual([data.path, data.side, data.lines, quote], ["lib.ts", "head", [3, 3], line]);
  await find(".code .marker.comment").click();
  const opened = await page.evaluate(() => performance.timeOrigin);
  const reply = "Yes, I will update it.";
  agent("reply", { thread_id: thread.id, body: reply, claim: true });
  await find(".reply").filter({ hasText: reply }).waitFor();
  assert.equal(await page.evaluate(() => performance.timeOrigin), opened);
  await page.keyboard.press("Escape");

  // 6. A held response can be withdrawn without the author ever seeing it.
  const gate = (commit, revision, allowed) => {
    const result = spawnSync(
      command,
      [
        "gate",
        commit,
        "--review",
        review_id,
        "--revision",
        String(revision),
        "--option",
        "ready",
        "--json",
      ],
      options,
    );
    assert.equal(result.status, allowed ? 0 : 1, result.stderr);
    assert.equal(JSON.parse(result.stdout).allowed, allowed);
  };
  const respond = async (label, note, flag = false) => {
    await find(".top .answer").filter({ hasText: label }).click();
    await find("dialog textarea").fill(note);
    if (flag) await button("Flag this review").click();
    await button("Record response").click();
  };
  const delivered = (cursor, revision, id, note) => {
    const result = agent("wait", { reviews: [review_id], until: "response", cursor });
    assert.equal(result.events.length, 1);
    const [event] = result.events;
    assert.equal(event.type, "response.set");
    assert.deepEqual([event.revision, event.option.id, event.note], [revision, id, note]);
    return result.cursor;
  };
  const reopen = async (id) => {
    await button("Launcher").click();
    await find(".entry button").filter({ hasText: submission.title }).click();
    await find(`.reading .item.current[data-item="${id}"]`).waitFor();
    await find(`.file.current[data-path="${items.find((item) => item.id === id).path}"]`).waitFor();
  };
  await check("call");
  await progress(2);
  await reopen("expected");
  await check("expected");
  await progress(3);
  await reopen("call");
  await item("offset").locator(".itemLink").click();
  await respond("Request changes", "Withdraw this request.");
  await find(".top .hold button").click();
  await find(".top .answer").first().waitFor();
  assert.equal(agent("status", { review_id }).review.status, "pending");
  // Keep both real deliveries short on CI. The first undo used the full default.
  cli("config", "set", "review.undo_ms=1500");
  await respond("Request changes", "Fix the offset.");
  await find(".top .hold").waitFor();
  await page.goBack();
  await find('.reading .item.current[data-item="call"]').waitFor();
  const cursor = delivered(feedback.cursor, 1, "adjust", "Fix the offset.");
  gate(head, 1, false);
  await find(".top .response").filter({ hasText: "Request changes" }).waitFor();

  await find(".launcher").waitFor();
  await page.keyboard.press("Escape");
  await page.goForward();
  await find('.reading .item.current[data-item="offset"]').waitFor();
  const revisedHead = commit(3);
  const revised = agent("revise", {
    review_id,
    head: revisedHead,
    items,
    notes: "Fixed the offset.",
  });
  assert.equal(revised.revision, 2);
  assert.deepEqual(revised.carried.sort(), ["call", "expected"]);
  await find(".top .link").filter({ hasText: "Open newer revision 2" }).click();
  const source = (text) => find(".code .source").filter({ hasText: text });
  await source("return value + 3;").waitFor();
  await progress(2);
  assert.equal(await item("offset").getByRole("checkbox").isChecked(), false);
  for (const id of revised.carried) assert.ok(await item(id).getByRole("checkbox").isChecked());
  gate(revisedHead, 2, false);
  await check("offset");
  await progress(3);
  const message = "Ready. The offset is correct now.\nThe sample matches the new total.";
  await respond("Approve", message, true);
  await find(".top .hold").waitFor();
  await page.reload();
  delivered(cursor, 2, "ready", message);
  gate(revisedHead, 2, true);
  gate(revisedHead, 1, false);
  await find(".top .response").filter({ hasText: "Approve" }).waitFor();

  // 7. Reopen the resolved entry and inspect the earlier code and check-offs.
  await find(".queue").getByText("No pending reviews").waitFor();
  await button("Flagged").click();
  const flagButton = button(`Flag ${submission.title}`);
  const cleared = page.getByRole("button", { name: `Flag ${submission.title}`, pressed: false });
  await flagButton.click();
  await cleared.waitFor();
  await flagButton.click();
  await page.getByRole("button", { name: `Flag ${submission.title}`, pressed: true }).waitFor();
  await flagButton.click();
  await cleared.waitFor();
  await button("Flagged").click();
  await button("Flagged").click();
  await find(".resolved").filter({ hasText: "Resolved · 0" }).waitFor();
  await button("Flagged").click();
  await find(".resolved").filter({ hasText: "Resolved · 1" }).waitFor();
  const mode = page.getByLabel("Blocking filter");
  await mode.selectOption({ label: "Non-blocking" });
  await find(".resolved").filter({ hasText: "Resolved · 0" }).waitFor();
  await mode.selectOption("any");
  const entry = find(".entry").filter({ hasText: submission.title });
  await entry.getByText("Message", { exact: true }).click();
  const note = entry.locator("details p");
  await note.waitFor();
  assert.equal(await note.textContent(), message);
  await entry.getByRole("button").filter({ hasText: submission.title }).click();
  await page.getByLabel("Revision", { exact: true }).selectOption("1");
  // Both revisions have an offset item. The old list remains clickable
  // while the reader is loading the selected revision.
  await find(".top .response").filter({ hasText: "Request changes · Revision 1" }).waitFor();
  await item("offset").locator(".itemLink").click();
  await source(line.trim()).waitFor();
  await progress(3);
  assert.equal(await find(".top .response").textContent(), "Request changes · Revision 1");
  await find(".code .marker.comment").click();
  await find(".blurb").getByText(question).waitFor();
  await page.keyboard.press("Escape");

  // 8. Use a second repository that has never been submitted for review.
  const other = sample(join(root, "explore"), env);
  options.cwd = other.repo;
  assert.match(cli("."), /window/);
  await page.waitForURL((url) => url.hash.startsWith("#explore="));
  await find('.file[data-path="main.ts"]').click();
  await source("math.compute").locator(".t-keyword").first().waitFor();
  assert.equal(await button("Summary").count(), 0);
  await point(page, "math.compute", "compute");
  const doc = find(".signature .documentation");
  await doc.waitFor();
  assert.equal(await doc.textContent(), computeDoc);
  await page.keyboard.press("g");
  await find('.code[aria-label="lib.ts"] .row.active')
    .filter({ hasText: "function compute" })
    .waitFor();
  await page.keyboard.press("Control+Shift+f");
  await page.getByLabel("Search in all files", { exact: true }).fill("logTotals");
  await find(".results button").filter({ hasText: "logTotals" }).waitFor();
  await button("Close locations").click();
  await button("Compare with").click();
  const picker = page.getByLabel("Search branches, tags or commits");
  await picker.fill(other.base);
  await picker.press("Enter");
  await source("return value + 1;").waitFor();
  const body = "Keep this calculation here?";
  await comment(page, line.trim(), body);
  const list = agent("list", { repo: other.repo, open_threads: true });
  assert.deepEqual(list.reviews, []);
  assert.equal(list.threads.length, 1);
  const [standalone] = list.threads;
  assert.ok(!standalone.review);
  assert.equal(standalone.comments[0].body, body);
  assert.equal(standalone.original.data.path, "lib.ts");
  assert.equal(standalone.original.quote, line);

  // 9. Show a list of places in the existing window and follow one.
  const context = agent("context", { repo: other.repo });
  const locations = [
    { path: "lib.ts", lines: [3, 3], quote: line, reason: "The offset" },
    { path: "main.ts", lines: [2, 2], quote: "math.compute", reason: "The call site" },
  ];
  const shown = agent("show", { repo: other.repo, view: context.view, title: "Totals", locations });
  assert.equal(shown.view, context.view);
  assert.deepEqual(
    shown.locations.map((p) => p.status),
    ["found", "found"],
  );
  for (const place of locations) await find(".agentPlace").getByText(place.reason).waitFor();
  await find(".agentPlace").getByText("The call site").click();
  await find(".code .range").filter({ hasText: "math.compute" }).waitFor();

  // 10. Check the setting in the daemon on either side of the live notice's Undo.
  const setting = "viewer.signature_delay_ms";
  const delay = () => JSON.parse(cli("config", "get", setting)).settings[0].value;
  const before = delay();
  assert.equal(before, 0);
  cli("config", "set", `${setting}=100`);
  assert.equal(delay(), 100);
  const notice = find(".messages > div").filter({
    hasText: /author.*viewer\.signature_delay_ms.*100/,
  });
  await notice.getByText("Undo", { exact: true }).click();
  await find(".messages > div")
    .filter({ hasText: /browser:.*viewer\.signature_delay_ms/ })
    .waitFor();
  assert.equal(delay(), before);

  // Exercise a fresh MCP submission too, after the queue and gate assertions.
  // Its own retry over the CLI must recover exactly the same receipt.
  options.cwd = repo;
  const viaMcp = { ...submission, key: "mcp-first" };
  const launcher = button("Launcher");
  const background = () => launcher.evaluate((el) => getComputedStyle(el).backgroundColor);
  await page.mouse.move(0, 0);
  const resting = await background();
  await launcher.hover();
  assert.notEqual(await background(), resting);
  await page.mouse.move(0, 0);
  await launcher.focus();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Shift+Tab");
  assert.ok(await launcher.evaluate((el) => el.matches(":focus-visible")));
  assert.notEqual(await background(), resting);

  // First visit. A clock behind every submission must not count old reviews.
  await page.evaluate(() => sessionStorage.removeItem("rvw.launcher"));
  await page.addInitScript(() => Object.defineProperty(performance, "timeOrigin", { value: 0 }));
  const initial = page.waitForResponse("**/owner/inbox/0");
  await page.goto(link);
  assert.equal((await (await initial).json()).arrivals, 0);
  await page.waitForFunction(() => sessionStorage.getItem("rvw.launcher"));

  // Returning to this store, count arrivals even during a delayed read.
  const release = Promise.withResolvers();
  const firstRead = page.waitForRequest("**/owner/inbox/*");
  await page.route(
    "**/owner/inbox/*",
    async (route) => {
      await release.promise;
      await route.continue();
    },
    { times: 1 },
  );
  await page.goto(link);
  await firstRead;
  await source("return value + 3;").waitFor();
  const fresh = submitMcp(server, env, viaMcp);
  release.resolve();
  assert.notEqual(fresh.review_id, review_id);
  assert.deepEqual(fresh.stats, receipt.stats);
  assert.deepEqual(fresh.warnings, receipt.warnings);
  assert.deepEqual(
    fresh.items.map((item) => item.url),
    items.map((item) => `${fresh.url}/${item.id}`),
  );
  assert.deepEqual(facts(agent("submit", viaMcp)), facts(fresh));
  const count = launcher.locator(".arrivals");
  await count.filter({ hasText: /^1$/ }).waitFor();
  // A revision of the review already counted must not add another arrival.
  agent("revise", { review_id: fresh.review_id, head: revisedHead, items, notes: "Another pass." });
  const reading = page.waitForResponse(
    async (response) =>
      response.url().includes("/owner/inbox/") &&
      (await liveBody(response))?.queue.some((entry) => entry.review.title === "Another review"),
  );
  agent("submit", { ...submission, key: "another", title: "Another review", mode: "non_blocking" });
  const inbox = await reading;
  assert.equal(inbox.request().method(), "GET");
  assert.equal((await inbox.json()).arrivals, 2);
  await count.filter({ hasText: /^2$/ }).waitFor();

  // A position from another store can still be in range.
  await page.evaluate(() => {
    sessionStorage["rvw.launcher"] = sessionStorage["rvw.launcher"].replace(/^.*:/, "other:");
  });
  const reset = page.waitForResponse("**/owner/inbox/*");
  await page.reload();
  assert.equal((await (await reset).json()).arrivals, 0);
  await source("return value + 3;").waitFor();
  assert.equal(await count.count(), 0);
  agent("submit", { ...submission, key: "after-reset" });
  await count.filter({ hasText: /^1$/ }).waitFor();

  // A full storage area must not prevent an in-memory acknowledgement.
  await page.evaluate(() => {
    const save = Storage.prototype.setItem;
    Storage.prototype.setItem = function (key, value) {
      if (key === "rvw.launcher") throw new DOMException("Full", "QuotaExceededError");
      save.call(this, key, value);
    };
  });
  await launcher.click();
  await find(".launcher").waitFor();
  await page.keyboard.press("Escape");
  await launcher.waitFor();
  assert.equal(await count.count(), 0);

  assert.equal(app.windows().length, 1);
  assert.deepEqual(errors, []);
});

// 11. Measurements use real repositories and are reported separately.
test("The budgets page records both repository sizes", () => {
  const report = readFileSync("docs/budgets.md", "utf8");
  assert.match(report, /\b5,?000\b/);
  assert.match(report, /\b50,?000\b/);
  assert.match(report, /percentile|p95/i);
  assert.match(report, /\bmiss(?:ed|es)?\b/i);
  // Check that measurements are present for both repositories. A missed budget
  // belongs in the report and must not prevent someone from running this test.
  const rows = report.split("\n").filter((line) => line.startsWith("| "));
  const row = (budget) => {
    const line = rows.find((candidate) => candidate.startsWith(`| ${budget}`));
    assert.ok(line, `Expected a row for ${budget}`);
    // Every number carries the date and commit it was measured at.
    assert.match(
      line,
      /\| \d{4}-\d{2}-\d{2}, [0-9a-f]{7,40} \|$/,
      `Expected a date and commit in the last cell for ${budget}`,
    );
    return line;
  };
  const results = (budget, pattern) => {
    const samples = row(budget).match(pattern);
    assert.equal(samples?.length, 2, `Expected a result for both trees in ${budget}`);
  };
  for (const budget of [
    "Open a link from a chat window",
    "Open a prefetched file",
    "Open a cold 5,000-line file",
    "Open rendered Markdown",
    "Mark matches in a 20,000-line file",
    "First snapshot search result",
    "Scroll a 20,000-line file",
    "Mark the code under the pointer",
    "Open a comment blurb",
    "Show an agent's location list",
    "Ready parser definition jump",
    "Fetched definition list",
    "Submit 20 files",
  ]) {
    results(budget, /\d+(?:\.\d+)? \/ \d+(?:\.\d+)? \/ \d+(?:\.\d+)?/g);
  }
  // Indexed jumps were measured on one TypeScript fixture. Either p95 outcome is valid.
  const [, , , fixture, rust, outcome] = row("Ready indexed definition jump").split("|");
  assert.match(
    fixture.trim(),
    /^TypeScript fixture · \d+(?:\.\d+)? \/ \d+(?:\.\d+)? \/ \d+(?:\.\d+)?$/,
  );
  assert.equal(rust.trim(), "—");
  assert.match(outcome.trim(), /^p95 (?:met|missed)\b/);
  // The latest index and resolve runs recorded medians only.
  for (const budget of ["Build the index cold", "Resolve every identifier"]) {
    results(budget, / \d+(?:\.\d+)? median \|/g);
  }
  assert.match(
    row("Idle daemon memory"),
    /^\| Idle daemon memory \|[^|]+\| [\d.]+ MB \| [\d.]+ MB \|/,
  );
  const [, recorded] = row("Client JavaScript at startup").match(/\| ([\d,]+) bytes\b/);
  const page = readFileSync("client/dist/index.html", "utf8");
  const scripts = [...page.matchAll(/(?:src|href)="(\/assets\/[^"]+\.js)"/g)];
  assert.ok(scripts.length);
  const bytes = scripts
    .map(([, path]) => gzipSync(readFileSync(`client/dist${path}`), { level: 9 }).length)
    .reduce((sum, size) => sum + size);
  assert.ok(bytes < 200_000, `Client JavaScript at startup is ${bytes} bytes`);
  // Small changes to the client leave the row alone.
  assert.ok(
    Math.abs(bytes - recorded.replaceAll(",", "")) < bytes / 10,
    `docs/budgets.md records ${recorded} bytes of client JavaScript at startup, and it is ${bytes}`,
  );
});
