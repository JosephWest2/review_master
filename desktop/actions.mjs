import assert from "node:assert/strict";
import { execFile, execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { promisify } from "node:util";
import { change, saved } from "./installation.mjs";
import { comparison, layout, routesApply, setLayout, showing, since } from "./responses.mjs";

function toolCall(name, args) {
  return {
    jsonrpc: "2.0",
    id: 1,
    method: "tools/call",
    params: {
      name,
      arguments: args,
      _meta: {
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
      },
    },
  };
}

function tools(root, env, rvw, session = "author") {
  const repo = join(root, "thread-test");
  const run = (args, input) =>
    JSON.parse(
      execFileSync(rvw, args, {
        env: { ...env, RVW_SESSION: session },
        cwd: repo,
        input: JSON.stringify(input),
        encoding: "utf8",
      }),
    );
  function mcp(name, args) {
    const result = run(["mcp"], toolCall(name, args));
    assert.equal(result.result?.isError, false, JSON.stringify(result));
    return result.result.structuredContent;
  }
  return { repo, run, mcp };
}

// Holds what the reader loads while a person goes on. The route stays in place
// between steps: a request can slip past one that comes and goes.
async function heldLoads(page) {
  const read = /\/owner\/(get_review|get_exploration|explore)$/;
  // A look for changes on disk is no answer to a step.
  const loads = (request) => read.test(request.url()) && !request.postDataJSON().refresh;
  const through = (route) => route.continue();
  let answer = through;
  let started = 0;
  let running = 0;
  await page.route(read, async (route) => {
    started++;
    running++;
    await answer(route);
    // One that the reader has dropped has no response.
    const response = await route.request().response();
    await response?.finished();
    running--;
  });
  await routesApply(page);
  const take = (step) => (typeof step === "string" ? page.keyboard.press(step) : step());
  // A step that asks for something, until it has asked.
  const asks = (step) => async () => {
    const asked = page.waitForRequest(loads);
    await take(step);
    await asked;
  };
  return {
    asks,
    loads,
    // The first step starts a load, and the others come before it lands.
    async during(first, ...steps) {
      const done = Promise.withResolvers();
      answer = async (route) => {
        await done.promise;
        await route.continue();
      };
      await asks(first)();
      for (const step of steps) await take(step);
      answer = through;
      done.resolve();
    },
    async refuse(step) {
      let refused = 0;
      answer = (route) => {
        refused++;
        return route.fulfill({ status: 500, body: "{}" });
      };
      await step();
      answer = through;
      return refused;
    },
    // One load can lead to another. Wait until none has.
    async quiet() {
      for (let seen = -1; running || seen !== started; ) {
        seen = started;
        await page.evaluate(
          () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
        );
      }
    },
    end: () => page.unrouteAll({ behavior: "wait" }),
  };
}

// Both waits describe the base pane. The thread stays on revision 1's head.
export async function previousRevisionPush(page, root, env, rvw, { agent }) {
  const repo = join(root, "thread-test");
  const path = "selection-peek.js";
  const file = join(repo, path);
  const original = readFileSync(file);
  const [commit, content_id] = execFileSync("git", ["rev-parse", "HEAD", `HEAD:${path}`], {
    cwd: repo,
    env,
    encoding: "utf8",
  })
    .trim()
    .split("\n");
  const { review_id, url } = agent("submit", {
    repo,
    head: "HEAD",
    mode: "non_blocking",
    title: "Previous pane",
    items: [{ path }],
  });
  try {
    writeFileSync(file, "future\n");
    agent("revise", { review_id, head: "WORKTREE", notes: "Replace function" });
  } finally {
    writeFileSync(file, original);
  }
  const field = page.locator(".blurb textarea");
  await page.goto(url);
  await page.locator(".source").filter({ hasText: "future" }).first().waitFor();
  await since(page, 1);
  const labels = [];
  for (const [layout, key, push] of [
    ["Split", "p", true],
    ["Unified", "c", true],
    ["Unified", "c", false],
  ]) {
    await setLayout(page, layout);
    const pane = page.locator(layout === "Split" ? ".code.split" : ".code:not(.split)");
    await pane
      .locator(".source")
      .filter({ hasText: "function twice" })
      .dblclick({ position: { x: 8, y: 8 } });
    await page.keyboard.press(key);
    labels.push(await page.locator(".blurbTitle b").textContent());
    if (key === "c" && push) await page.getByRole("checkbox", { name: "Push" }).check();
    await field.fill("Why?");
    await field.press("Control+Enter");
    if (push) {
      await page.getByText("You · Push").waitFor();
      await page.keyboard.press("Escape");
    }
    await field.waitFor({ state: "detached" });
  }
  const args = { reviews: [review_id], until: "push" };
  const { events } = agent("wait", args);
  // EOF cancels MCP waits. Keep stdin open until the reply starts.
  const wait = promisify(execFile)(rvw, ["mcp"], {
    cwd: repo,
    env: { ...env, RVW_SESSION: "author" },
    timeout: 10000,
  });
  wait.child.stdout.once("data", () => wait.child.stdin.end());
  wait.child.stdin.write(`${JSON.stringify(toolCall("wait_for_feedback", args))}\n`);
  const { result } = JSON.parse((await wait).stdout);
  assert.equal(result.isError, false, JSON.stringify(result));
  assert.deepEqual(result.structuredContent.events, events);
  assert.equal(events.length, 2);
  const data = { path, side: "head", lines: [1, 1], columns: [1, 8] };
  for (const { thread } of events) {
    assert.equal(thread.revision, 1);
    assert.equal(thread.original.quote, "function");
    assert.deepEqual(thread.original.data, data);
    assert.deepEqual(thread.original.source, { ...data, side: "base", commit, content_id });
  }
  // The marker in the left pane opens the discussion as it was written.
  await setLayout(page, "Split");
  await page.locator(".code.split .marker").first().click();
  await page.getByText("You · Push").waitFor();
  labels.push(await page.locator(".blurbTitle b").textContent());
  assert.doesNotMatch(await page.locator(".threadState").textContent(), /Outdated|Moved/);
  await page.keyboard.press("Escape");
  assert.deepEqual(labels, Array(4).fill(`${path} · base line 1 · 1–8`));
  const ordinary = agent("wait", { reviews: [review_id] })
    .events.filter((e) => e.type === "thread.created")
    .at(-1).thread;
  assert.equal(ordinary.revision, 1);
  assert.deepEqual(ordinary.original.data, data);
  assert.equal(ordinary.original.source, undefined);
  agent("withdraw", { review_id });
}

// With no reading list, the tree picks the first changed file. There is
// no old file to leave when the tree arrives.
export async function initialFeedback(page, root, { agent }) {
  const repo = join(root, "thread-test");
  const path = join(repo, "added-empty.txt");
  writeFileSync(path, "");

  const tree = "**/owner/file_tree";
  const feedback = page.getByRole("button", { name: /^Comments/ });
  const hold = page.getByLabel("Hold until I publish");
  const field = page.locator(".blurb textarea");
  for (const typing of [false, true]) {
    // Reopening the same review would restore its selected file.
    const review = agent("submit", {
      repo,
      base: "HEAD",
      head: "WORKTREE",
      mode: "non_blocking",
      items: [],
    });
    const release = Promise.withResolvers();
    const pause = async (route) => {
      await release.promise;
      await route.continue();
    };
    await page.route(tree, pause);
    try {
      await page.goto(review.url);
      await feedback.click();
      await hold.waitFor();
      await feedback.focus();
      const text = "Draft before file selection";
      if (typing) {
        await page.getByText("Comment on review", { exact: true }).click();
        await field.fill(text);
        await field.evaluate((el) => el.setSelectionRange(3, 9, "backward"));
      }
      assert.ok(
        await page.getByText("Select a file to start reading.", { exact: true }).isVisible(),
      );
      release.resolve();
      await page.getByText("Empty file", { exact: true }).waitFor();
      if (typing) {
        assert.ok(await field.isVisible());
        assert.deepEqual(
          await field.evaluate((el) => [
            document.activeElement === el,
            el.value,
            el.selectionStart,
            el.selectionEnd,
            el.selectionDirection,
          ]),
          [true, text, 3, 9, "backward"],
        );
      } else {
        assert.ok(await hold.isVisible());
        assert.ok(await feedback.evaluate((el) => document.activeElement === el));
      }
      await page.keyboard.press("Escape");
    } finally {
      release.resolve();
      await page.unroute(tree, pause);
      agent("withdraw", { review_id: review.review_id });
    }
  }
  unlinkSync(path);
}

export async function publishedDiscussions(page, root, env, rvw, pair, { agent }) {
  const { repo, run, mcp } = tools(root, env, rvw, "reader-helper");
  const path = "selection-changes.txt";
  const review = agent("submit", { repo, head: "HEAD", base: "HEAD~1", items: [{ path }] });
  const review_id = review.review_id;
  const goto = async (side) => {
    await page.locator(".code .source").first().waitFor();
    await page.keyboard.press("Control+g");
    await page.getByLabel("Line side").selectOption(side);
    await page.getByLabel("Line number").fill("102");
    await page.keyboard.press("Enter");
    const line = page.locator(".code .source").filter({ hasText: new RegExp(`^${side} 102$`) });
    await report(
      page,
      () => line.dblclick({ position: { x: 8, y: 8 } }),
      (c) => c.selection?.start.line === 102 && c.selection.side === side,
    );
  };
  for (const side of ["base", "head"]) {
    const reviewing = side === "base";
    if (reviewing) {
      // The footer is usable before the first rows arrive. Loading them
      // must leave the menu open and the focus on the chosen control.
      const rows = "**/owner/file_rows";
      const release = Promise.withResolvers();
      const pause = async (route) => {
        await release.promise;
        await route.continue();
      };
      const feedback = page.getByRole("button", { name: /^Comments/ });
      const hold = page.getByLabel("Hold until I publish");
      await page.route(rows, pause);
      try {
        await page.goto(review.items[0].url);
        await feedback.click();
        await hold.waitFor();
        await feedback.focus();
        assert.equal(await page.locator(".code .source").count(), 0);
        release.resolve();
        await page.locator(".code .source").first().waitFor();
        assert.ok(await hold.isVisible());
        assert.ok(await feedback.evaluate((el) => el === document.activeElement));
      } finally {
        release.resolve();
        await page.unroute(rows, pause);
      }
      await hold.click();
      await feedback.filter({ hasText: "Holding" }).waitFor();
      await page.getByText("Comment on review", { exact: true }).click();
      const field = page.locator(".blurb textarea");
      await field.fill("A private draft");
      await field.press("Control+Enter");
      await field.waitFor({ state: "detached" });
    } else {
      execFileSync(rvw, [join(repo, path), "--compare", "HEAD~1"], { env });
      await pair();
      await page.waitForURL((url) => url.hash.startsWith("#explore="));
    }
    await goto(side);
    const { file, snapshot, selection } = mcp("get_context", reviewing ? { review_id } : { repo });
    assert.equal(file, path);
    const body = `Why is this ${side} value safe?`;
    const args = { ...snapshot, anchor: { path: file, selection }, body };
    await page.keyboard.press("Escape");
    // Move to another line and keep typing while the selected code is sent.
    const draft = page.locator(".blurb textarea");
    const note = page.locator('.code .marker.annotation[aria-label*="Viewer only"]');
    if (reviewing) {
      const annotation = mcp("annotate", {
        review_id,
        set: "Notes",
        notes: [
          { path, side, lines: [104, 105], quote: "base 104\nbase 105", body: "Viewer only" },
        ],
      });
      assert.equal(annotation.notes[0].status, "found");
      await note.waitFor();
      await page
        .locator(".code .source")
        .filter({ hasText: /^base 103$/ })
        .hover();
      await page.keyboard.press("c");
      await draft.fill("Still drafting");
    }
    const { thread_id } = reviewing
      ? mcp("start_thread", args)
      : run(["thread", "start", "--input", "-"], args);
    const feedback = agent("wait", reviewing ? { reviews: [review_id] } : { repo });
    assert.doesNotMatch(JSON.stringify(feedback), /A private draft|Still drafting|Viewer only/);
    const event = feedback.events.find((e) => e.thread?.id === thread_id);
    assert.equal(event.type, "thread.created");
    assert.equal(event.session, "reader-helper");
    assert.equal(event.thread.original.quote, side);
    assert.equal(event.thread.original.data.side, side);
    const marker = page.locator(`.code .marker.unread[aria-label*="${body}"]`);
    await marker.waitFor();
    if (reviewing) {
      assert.ok(await note.isVisible());
      assert.equal(agent("status", { review_id }).threads.length, 1);
      assert.equal(await draft.inputValue(), "Still drafting");
      assert.ok(await draft.evaluate((el) => document.activeElement === el));
      await draft.press("Escape");
    }
    await marker.click();
    const reply = page.locator(".reply").filter({ hasText: body });
    await reply.getByText("reader-helper", { exact: true }).waitFor();
    await page.keyboard.press("Escape");
    if (reviewing) {
      await page.getByRole("button", { name: /^Comments.*1 held/ }).waitFor();
      continue;
    }
    // Two threads on one line take turns, starting with the unopened one.
    const other = "Another question";
    run(["thread", "start", "--input", "-"], { ...args, body: other });
    const both = page.locator(`.code .marker[aria-label*="${other}"]`);
    for (const text of [other, body]) {
      await both.click();
      await page.locator(".reply").filter({ hasText: text }).waitFor();
      await page.keyboard.press("Escape");
    }
  }
  agent("withdraw", { review_id });
}

// The 5,000-line file is a comparison on desktop and a snapshot in the
// browser. Its first two annotations share a marker over the thumb.
async function scrollStrip(page, code, marker) {
  const strip = page.locator(".marks");
  const thumb = strip.locator(".viewport");
  const box = await strip.boundingBox();
  const x = box.x + box.width / 2;
  assert.equal(await code.evaluate((el) => el.offsetWidth - el.clientWidth), 0);
  assert.ok((await thumb.boundingBox()).height >= 20);
  await marker.hover();
  await page.mouse.down();
  await page.mouse.move(x - 120, box.y + box.height / 2, { steps: 4 });
  await page.waitForFunction(() => {
    const el = document.querySelector(".code");
    return Math.abs(el.scrollTop / (el.scrollHeight - el.clientHeight) - 0.5) < 0.05;
  });
  await page.mouse.move(x, box.y + box.height + 4);
  await page.mouse.up();
  await code.locator(".source").filter({ hasText: "label 4999" }).first().waitFor();
  assert.equal(await page.locator(".annotationBox").count(), 0);
  const end = await thumb.boundingBox();
  assert.ok(Math.abs(end.y + end.height - box.y - box.height) < 2);
  await page.mouse.move(x, end.y + end.height / 2);
  await page.mouse.down();
  await page.mouse.move(x, box.y - 5, { steps: 4 });
  await page.mouse.up();
  await code.locator(".source").filter({ hasText: "new value" }).first().waitFor();
  assert.equal(await code.evaluate((el) => el.scrollTop), 0);

  // Moving sideways cancels the click without scrolling to that position.
  const top = () => code.evaluate((el) => el.scrollTop);
  await marker.hover();
  const pressed = await marker.boundingBox();
  await page.mouse.down();
  await page.mouse.move(x - 150, pressed.y + pressed.height / 2 + 1);
  await page.mouse.up();
  await page.mouse.move(x, box.y + box.height * 0.6);
  await page.mouse.down();
  await page.mouse.move(x - 150, box.y + box.height * 0.6 + 1);
  await page.mouse.up();
  assert.equal(await top(), 0);
  assert.equal(await page.locator(".annotationBox").count(), 0);

  // The pressed marker can go away. Keep dragging outside the strip
  // and release over the source. Moving back without a button must do nothing.
  await marker.hover();
  await page.mouse.down();
  await page.mouse.move(x - 80, box.y + box.height * 0.2);
  const old = await marker.elementHandle();
  await strip.evaluate((el) => (el.style.height = "90%"));
  await old.evaluate((el) => el.remove());
  await page.mouse.move(x - 80, box.y + box.height * 0.45);
  await page.mouse.up();
  const middle = await top();
  const limit = await code.evaluate((el) => el.scrollHeight - el.clientHeight);
  assert.ok(Math.abs(middle / limit - 0.5) < 0.06);
  await page.mouse.move(x, box.y + box.height * 0.7);
  assert.equal(await top(), middle);
  assert.equal(await strip.evaluate((el) => el.classList.contains("dragging")), false);
  await strip.evaluate((el) => el.style.removeProperty("height"));
  await code.focus();
  await page.keyboard.press("PageDown");
  assert.ok((await top()) > middle);
  await page.keyboard.press("End");
  await code.locator(".source").filter({ hasText: "label 4999" }).first().waitFor();
  const last = await thumb.boundingBox();
  await page.mouse.move(x, last.y + last.height / 2);
  await page.mouse.down();
  await page.mouse.move(x, box.y + box.height / 2);
  await page.mouse.up();
  const halfway = await top();
  await page.keyboard.press("PageUp");
  assert.ok((await top()) < halfway);
  await page.keyboard.press("Home");
  await code.locator(".source").filter({ hasText: "new value" }).first().waitFor();
}

async function report(page, action, ready = () => true) {
  const sent = page.waitForResponse(
    (r) =>
      r.url().endsWith("/owner/viewer_state") &&
      r.ok() &&
      r.request().postDataJSON().active &&
      ready(r.request().postDataJSON().context),
  );
  await action();
  await sent;
}

function reported(page, text, side, timeout) {
  const options = timeout && { timeout };
  return page.waitForResponse((r) => {
    if (!r.url().endsWith("/owner/viewer_state") || !r.ok()) return false;
    const { target } = r.request().postDataJSON().context;
    return target?.text === text && (!side || target.side === side);
  }, options);
}

async function settledTarget(page, code) {
  const reports = [];
  const record = (r) => {
    if (r.url().endsWith("/owner/viewer_state")) reports.push(r.postDataJSON());
  };
  page.on("request", record);
  try {
    const sweep = (steps) =>
      code.evaluate((host, steps) => {
        const rows = [...host.querySelectorAll(".source")].filter((e) =>
          /^label [0-2]$/.test(e.textContent),
        );
        const move = (row) => {
          const { left, top, height } = row.getBoundingClientRect();
          host.dispatchEvent(
            new PointerEvent("pointermove", {
              bubbles: true,
              clientX: left + 4,
              clientY: top + height / 2,
            }),
          );
          if (!row.closest(".row.active")) throw Error("Pointer did not move the mark locally");
        };
        if (steps === 1) return move(rows[2]);

        // A real frame can take longer than the 100 ms quiet period. Advance
        // only the timers created during this synchronous sweep.
        const { setTimeout, clearTimeout } = window;
        const timers = new Set();
        let now = 0;
        window.setTimeout = (fn, delay = 0) => {
          const timer = { fn, due: now + delay };
          timers.add(timer);
          return timer;
        };
        window.clearTimeout = (timer) => {
          if (!timers.delete(timer)) clearTimeout(timer);
        };
        try {
          for (let i = 0; i < steps; i++) {
            const last = i === steps - 1;
            move(rows[last ? 2 : i % 2]);
            now += last ? 100 : 99;
            for (const timer of timers) {
              if (timer.due <= now) {
                timers.delete(timer);
                timer.fn();
              }
            }
          }
        } finally {
          window.setTimeout = setTimeout;
          window.clearTimeout = clearTimeout;
        }
      }, steps);
    await report(
      page,
      () => sweep(16),
      (c) => c.target?.text === "label 2",
    );
    assert.equal(reports.length, 1, "only the settled target is reported");
    await sweep(1);
    await page.keyboard.press("Shift");
    await code.dispatchEvent("scroll");
    await page.waitForTimeout(250);
    assert.equal(reports.length, 1, "unchanged context stays local");
    return reports[0];
  } finally {
    page.off("request", record);
  }
}

export async function viewerActions(
  page,
  root,
  env,
  rvw,
  { agent, path, review },
  t,
  exploring = false,
) {
  const { repo, run, mcp } = tools(root, env, rvw);
  const target = exploring ? { repo } : { review_id: review.review_id };
  const code = page.locator(".code");
  const row = (text) => code.locator(".source").filter({ hasText: text }).first();
  const press = (key) => page.keyboard.press(key);
  await row("new value").waitFor();
  // The file tree and the scrollbar are distinct from the source by
  // their surfaces. Check the rendered styles, including the thumb.
  const surfaces = await page.evaluate(() => {
    const style = (selector) => getComputedStyle(document.querySelector(selector));
    const background = (selector) => style(selector).backgroundColor;
    return {
      edges: [
        style(".top").borderBottomWidth,
        style("aside").borderRightWidth,
        style(".toolbar").borderBottomWidth,
        style(".marks").borderLeftWidth,
        style(".viewport").borderTopWidth,
        style(".viewport").borderBottomWidth,
        style("footer").borderTopWidth,
      ],
      paper: background("html"),
      tree: background("aside"),
      track: background(".marks"),
      thumb: background(".viewport"),
    };
  });
  assert.ok(
    surfaces.edges.every((width) => width === "0px"),
    JSON.stringify(surfaces),
  );
  assert.notEqual(surfaces.tree, surfaces.paper);
  assert.notEqual(surfaces.track, surfaces.paper);
  assert.notEqual(surfaces.thumb, surfaces.track);
  await report(
    page,
    () => row("new value").dblclick(),
    (c) => c.selection?.start.line === 3,
  );
  const context = agent("context", target);
  assert.ok(!context.opening && context.file === path, JSON.stringify(context));
  assert.equal(context.target.line, 3);
  assert.equal(context.selection.start.line, 3);
  assert.ok(context.visible.head[0] <= 3 && context.visible.head[1] >= 3);
  assert.equal(mcp("get_context", target).view, context.view);
  const settled = await settledTarget(page, code);
  assert.deepEqual(mcp("get_context", target).target, settled.context.target);
  const list = {
    ...target,
    agent: "Guide",
    title: "**Walkthrough**",
    locations: [
      { path, lines: [1, 1], quote: "🍐 e\u0301 日本語", reason: "**First** result" },
      { path, lines: [9, 9], quote: "new value", reason: "Where it changed" },
      { path, lines: [2, 2], quote: "nowhere", reason: "Vanished text" },
    ],
  };
  // End the measurement after a paint containing all three rendered reasons.
  const moving = await page.evaluate(() => {
    window.painted = new Promise((resolve) => {
      const observer = new MutationObserver(() => {
        if (document.querySelectorAll(".results button .markdown").length !== 3) return;
        observer.disconnect();
        requestAnimationFrame(() => requestAnimationFrame(() => resolve(Date.now())));
      });
      observer.observe(document.body, { subtree: true, childList: true });
    });
    // An unchanged target must not suppress the acknowledgement, even
    // while the pointer keeps moving outside the code.
    const move = () => window.dispatchEvent(new PointerEvent("pointermove"));
    move();
    return setInterval(move, 16);
  });
  const acknowledged = page.waitForResponse(
    (r) =>
      r.url().endsWith("/owner/viewer_state") &&
      r.ok() &&
      r.request().postDataJSON().ack > settled.ack,
  );
  const start = Date.now();
  const result = agent("show", list);
  await acknowledged;
  await page.evaluate((timer) => clearInterval(timer), moving);
  assert.equal(result.view, context.view);
  assert.deepEqual(
    result.locations.map((p) => p.status),
    ["found", "corrected", "unverified"],
  );
  assert.deepEqual(result.locations[1].lines, [3, 3]);
  const panel = page.locator(".locations");
  await panel.getByText("Where it changed").waitFor();
  // Only the place with a problem has a mark, which says what it is.
  await panel.getByText("Its quote does not match one place here", { exact: true }).waitFor();
  assert.equal(await panel.getByText(/^(found|corrected)$/).count(), 0);
  await panel.getByText("Vanished text").waitFor();
  t.diagnostic(
    `CLI start to painted list with reasons (${exploring ? "exploration" : "review"}) ${(await page.evaluate(() => window.painted)) - start} ms`,
  );
  await panel.locator("strong").filter({ hasText: "First" }).waitFor();
  await panel.getByText("Guide · author").waitFor();
  assert.equal(await panel.locator("button.agentPlace:disabled").count(), 1);
  assert.equal(await code.locator(".range").count(), 0);
  await press("F8");
  await code.locator(".range").filter({ hasText: "日本語" }).waitFor();
  await press("Shift+F8");
  await code.locator(".range").filter({ hasText: "new value" }).waitFor();
  await press("F8");
  await code.locator(".range").filter({ hasText: "日本語" }).waitFor();
  await panel.getByRole("button", { name: "Close locations" }).click();
  const base = { path, side: "base", quote: "old column", lines: [3, 3] };
  const single = mcp("show", { ...target, locations: [base] });
  assert.equal(single.locations[0].status, exploring ? "unverified" : "found");
  if (exploring) {
    await panel.locator("button:disabled").waitFor();
    await panel.getByRole("button", { name: "Close locations" }).click();
  } else {
    await code.locator(".range").filter({ hasText: "old column" }).waitFor();
    await press("d");
    await row("old column").waitFor({ state: "detached" });
    await row("new value").waitFor();
    assert.equal(await code.locator(".range").count(), 0);
    await press("Alt+ArrowLeft");
    await code.locator(".range").filter({ hasText: "old column" }).waitFor();
    await press("Alt+ArrowLeft");
    await code.locator(".range").filter({ hasText: "日本語" }).waitFor();
  }
  const name = "crates/server/src/settings/registry.rs";
  const table = `| Where | Again | Meaning |\n|---|---|---|\n| \`${name}\` | \`${name}\` | Ordinary words |`;
  const notes = {
    ...target,
    agent: "Guide",
    set: "Overview",
    notes: [
      { path, lines: [1, 2], quote: "日本語", body: `**Read** together\n\n${table}` },
      { path, lines: [3, 3], quote: "new value", body: "Updated value" },
    ],
  };
  const marks = code.locator(".marker.annotation");
  const strip = page.locator(".threadMarks .annotation");
  const answer = agent("annotate", notes);
  assert.deepEqual(
    answer.notes.map((n) => n.status),
    ["found", "found"],
  );
  await marks.nth(1).waitFor();
  // The button counts them, and leads to the sets and who left them.
  // Names and notes are there before the daemon has read them as Markdown.
  const showsAtOnce = async (button, words) => {
    const answer = Promise.withResolvers();
    const hold = (route) => answer.promise.then(() => route.continue());
    await page.route("**/owner/markdown", hold);
    await button.click();
    await page.locator(".annotationBox section").filter({ hasText: words }).waitFor();
    answer.resolve();
    await page.waitForFunction(() => !document.querySelector(".annotationBox .md-source"));
    await page.unroute("**/owner/markdown", hold);
  };
  const counted = page.getByRole("button", { name: "Annotations · 2", exact: true });
  await showsAtOnce(counted, /Guide.*Overview.*2 notes/s);
  const sets = page.locator(".annotationBox section").filter({ hasText: "2 notes" });
  await sets.getByRole("button", { name: "Hide", exact: true }).click();
  await marks.first().waitFor({ state: "detached" });
  await sets.getByRole("button", { name: "Show", exact: true }).click();
  await marks.nth(1).waitFor();
  await sets.getByRole("button", { name: "Step through set" }).click();
  await panel.filter({ hasText: "Overview" }).getByText("Updated value").waitFor();
  await panel.getByRole("button", { name: "Close locations" }).click();
  // Two nearby notes share a slot on this 5,000-line file. Both
  // descriptions must be reachable, with no control covering the other.
  const shared = page.locator('.threadMarks .annotation[aria-label*="Updated value"]');
  await shared.waitFor();
  assert.match(await shared.getAttribute("aria-label"), /Read/);
  await scrollStrip(page, code, shared);
  for (const body of ["Read together", "Updated value"]) {
    await showsAtOnce(shared, /Overview.*(Read|Updated)/s);
    await page.locator(".annotationBox").filter({ hasText: body }).waitFor();
    await press("Escape");
  }
  // The first note arrives, then goes, while the second one's button is pressed.
  const second = { ...notes, notes: [notes.notes[1]] };
  const read = page.locator('.threadMarks .annotation[aria-label*="Read"]');
  const showing = async (set) => {
    agent("annotate", set);
    await read.waitFor({ state: set === notes ? "attached" : "detached" });
  };
  for (const [before, during] of [
    [second, notes],
    [notes, second],
  ]) {
    await showing(before);
    await shared.hover();
    await page.mouse.down();
    await showing(during);
    await page.mouse.up();
    await page.locator(".annotationBox").filter({ hasText: "Updated value" }).waitFor();
    await press("Escape");
  }
  await showing(notes);
  await press("n");
  await marks.first().waitFor({ state: "detached" });
  assert.equal(await strip.count(), 0);
  await press("n");
  await marks.first().click();
  await page.locator(".annotationBox strong").filter({ hasText: "Read" }).waitFor();
  // A table with long code fits the box.
  const [wide, room] = await page
    .locator(".annotationBox table")
    .evaluate((el) => [el.offsetWidth, el.parentElement.clientWidth]);
  assert.ok(wide <= room, `table of ${wide}px in ${room}px`);
  await press("Escape");
  notes.notes[0].body = "Replacement";
  assert.deepEqual(
    mcp("annotate", notes).notes.map((n) => n.status),
    ["found", "found"],
  );
  await code.locator(".annotation[aria-label*='Replacement']").waitFor();
  if (exploring) {
    const file = join(repo, path);
    const saved = readFileSync(file, "utf8");
    writeFileSync(file, saved.replace("new value", "inserted\nnew value"));
    await page.getByRole("button", { name: "Reload", exact: true }).click({ timeout: 12000 });
    await code.locator(".row[aria-label*='line 4'] .annotation").waitFor();
    writeFileSync(file, saved.replace("new value", "lost"));
    await page.getByRole("button", { name: "Reload", exact: true }).click({ timeout: 12000 });
    await page.getByText("Unverified notes").waitFor();
    // Only one is left. It comes with the code, which can be after the notes.
    await strip.waitFor();
    writeFileSync(file, saved);
  }
  const clear = { ...target, set: notes.set, clear: true };
  // The mark stays on its command when another one comes before it.
  const added = { ...notes, set: "Added" };
  await press("Control+Shift+p");
  await page.getByLabel("Find a command").fill("Hide annotations ·");
  const hides = page.locator("dialog .option");
  const marked = (set) => page.locator("dialog .chosen").filter({ hasText: set }).waitFor();
  await marked("Overview");
  agent("annotate", added);
  await hides.nth(1).waitFor();
  assert.match(await hides.first().textContent(), /Added/);
  await marked("Overview");
  // When its command goes, another one is marked.
  agent("annotate", clear);
  await marked("Added");
  await press("Escape");
  agent("annotate", { ...clear, set: added.set });
  agent("annotate", notes);
  await marks.first().waitFor();
  assert.deepEqual(mcp("annotate", clear).notes, []);
  await marks.first().waitFor({ state: "detached" });
  await strip.first().waitFor({ state: "detached" });
  assert.deepEqual(agent("annotate", clear).notes, []);
  // When the last set goes, so does its open list, and the focus is in the code.
  agent("annotate", notes);
  await page.getByRole("button", { name: /^Annotations ·/ }).click();
  await page.locator(".annotationBox section").first().waitFor();
  agent("annotate", clear);
  await page.waitForFunction(() => document.activeElement.matches(".code"));
  if (exploring) {
    // The strip already knows which notes share a display row. Hold the
    // page back until after dismissal, then check a warm click as well.
    const far = { path, lines: [4500, 4501], quote: "label 4496", body: "Far away" };
    agent("annotate", { ...notes, notes: [far] });
    await strip.waitFor();
    const pattern = "**/owner/file_rows";
    let held, loaded;
    const delay = (route) => {
      if (route.request().postDataJSON().offset > 4000) held = route;
      else return route.continue();
    };
    await page.route(pattern, delay);
    try {
      const requested = page.waitForRequest(
        (r) => r.url().endsWith("/owner/file_rows") && r.postDataJSON().offset > 4000,
      );
      const empty = reported(page, undefined);
      await strip.click();
      await requested;
      await page.locator(".annotationBox").getByText(far.body).waitFor();
      assert.ok(held);
      await press("Escape");
      await page.locator(".annotationBox").waitFor({ state: "detached" });
      await empty;
      assert.equal(agent("context", target).target, null);
      loaded = reported(page, far.quote);
    } finally {
      await held?.continue();
      await page.unroute(pattern, delay);
    }
    await loaded;
    await row(far.quote).waitFor();
    for (const c of [agent("context", target), mcp("get_context", target)]) {
      assert.equal(c.target.line, 4500);
      assert.ok(c.visible.head[0] <= 4500 && c.visible.head[1] >= 4500);
    }
    assert.equal(await page.locator(".annotationBox").count(), 0);
    await strip.click();
    await page.locator(".annotationBox").getByText(far.body).waitFor();
    await press("Escape");
    agent("annotate", clear);
    await strip.waitFor({ state: "detached" });
    await press("Home");
    await row("日本語").waitFor();
  }
  const flags = [
    "show",
    ...(exploring ? [] : ["--review", review.review_id]),
    "--at",
    "HEAD",
    "--compare",
    "HEAD~1",
    "--include",
    "labels",
    "--exclude",
    "test",
    "--contains",
    "new value",
    "--lacks",
    "old column",
    "--changed",
  ];
  run(flags);
  await page.locator(".filter b").filter({ hasText: "5" }).waitFor();
  const filters = mcp("get_context", target);
  assert.equal(filters.at, "HEAD");
  assert.equal(filters.compare, "HEAD~1");
  assert.deepEqual(filters.files, {
    include: "labels",
    exclude: "test",
    contains: "new value",
    lacks: "old column",
    changed: true,
  });
  mcp("show", {
    ...target,
    files: { include: ["*labels*"], exclude: null, lacks: null },
    compare: "none",
  });
  await page.locator(".filter b").filter({ hasText: "2" }).waitFor();
  assert.deepEqual(agent("context", target).files, {
    include: ["*labels*"],
    contains: "new value",
    changed: true,
  });
  run([
    "show",
    ...(exploring ? [] : ["--review", review.review_id]),
    "--no-filters",
    "--compare",
    exploring ? "HEAD~1" : "base",
  ]);
  await page.locator(".filter b").waitFor({ state: "hidden" });
  await row("old column").waitFor();
  assert.deepEqual(agent("context", target).files, {});

  // This whole file fits. A drag is still a drag even without a thumb.
  const small = "selection-additions.txt";
  await page.getByRole("treeitem").filter({ hasText: small }).click();
  await row("row 1").waitFor();
  agent("annotate", {
    ...notes,
    notes: [{ path: small, lines: [2, 2], quote: "row 2", body: "Read two" }],
  });
  await strip.waitFor();
  const track = page.locator(".marks");
  assert.ok(await track.locator(".viewport").isHidden());
  const marker = await strip.boundingBox();
  const x = marker.x + marker.width / 2;
  const y = marker.y + marker.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x - 160, y + 2);
  await page.mouse.move(x, y);
  await page.mouse.up();
  assert.equal(await page.locator(".annotationBox").count(), 0);
  // An agent's other annotations come and go without replacing the marker
  // being pressed, which would lose the click.
  const two = { path: small, lines: [2, 2], quote: "row 2", body: "Read two" };
  const nine = { path: small, lines: [9, 9], quote: "row 9", body: "Read nine" };
  agent("annotate", { ...notes, notes: [two, nine] });
  await strip.nth(1).waitFor();
  await strip.first().hover();
  await page.mouse.down();
  agent("annotate", { ...notes, notes: [two] });
  await strip.nth(1).waitFor({ state: "detached" });
  await page.mouse.up();
  await page.locator(".annotationBox").getByText("Read two").waitFor();
  await press("Escape");
  await code.focus();
  await press("Home");
  const box = await track.boundingBox();
  await page.mouse.move(x, box.y + box.height * 0.26);
  await page.mouse.down();
  await page.mouse.move(x, box.y + box.height * 0.89);
  await page.mouse.up();
  assert.equal(await code.locator(".row.active").getAttribute("data-row"), "0");
  agent("annotate", clear);
  await strip.waitFor({ state: "detached" });
  await page.getByRole("treeitem").filter({ hasText: path }).click();
  await row("new value").waitFor();
}

async function viewerVisits(page, root, agent, url, review_id, path) {
  // Hold the daemon's actual response while navigation and reports continue.
  let held = Promise.withResolvers();
  let lost = false;
  const events = "**/owner/events";
  const intercept = async (route) => {
    if (!held && !lost) return route.continue();
    const response = await route.fetch();
    const { show, ...json } = await response.json();
    if (lost) return route.fulfill({ response, json });
    // A poll that began while shows were lost can still bring one afterwards.
    if (show && held) {
      const gate = Promise.withResolvers();
      held.resolve({ seq: show.seq, release: gate.resolve });
      await gate.promise;
    }
    await route.fulfill({ response });
  };
  await page.route(events, intercept);
  const reported = (ready, review = review_id) =>
    page.waitForResponse(
      (r) =>
        r.url().endsWith("/owner/viewer_state") &&
        r.ok() &&
        (r.request().postDataJSON().context.snapshot.review_id ?? null) === review &&
        ready(r.request().postDataJSON()),
    );
  const submitted = () =>
    reported(({ context: c }) => c.snapshot.revision === 2 && !c.snapshot.exploration_id);
  const initial = submitted();
  await page.goto(url);
  const { view } = (await initial).request().postDataJSON();
  await change(page, "viewer.revisions_in_bar", true);
  const revision = page.getByLabel("Revision", { exact: true });
  const source = (text) => page.locator(".code .source").filter({ hasText: text }).first();
  await source("submitted version").waitFor();
  // A setting that comes after the show would be held back with it.
  await revision.waitFor();
  for (const via of ["revision", "history"]) {
    const result = agent("show", {
      review_id,
      view,
      files: { include: "selection" },
      locations: [{ path: "selection-changes.txt", lines: [1, 1], quote: "row 1\n" }],
    });
    assert.equal(result.locations[0].status, "found");
    const { seq, release } = await held.promise;
    held = via === "revision" ? Promise.withResolvers() : undefined;
    if (via === "revision") {
      const left = reported(({ context: c }) => c.snapshot.revision === 1);
      await revision.selectOption("1");
      await left;
      await source("earlier version").waitFor();
    } else {
      const left = reported(({ context: c }) => c.snapshot.exploration_id);
      await page.getByRole("button", { name: "At", exact: true }).click();
      await page.locator(".picker .choices button").filter({ hasText: "Working tree" }).click();
      await left;
      await source("live version").waitFor();
    }
    const returned = submitted();
    if (via === "revision") await revision.selectOption("2");
    else await page.goBack();
    await returned;
    await source("submitted version").waitFor();
    const acknowledged = reported(({ ack }) => ack === seq);
    release();
    await acknowledged;
    const context = agent("context", { review_id, view });
    assert.equal(context.file, path);
    assert.deepEqual(context.files, {});
    assert.deepEqual(context.not_shown.locations, ["selection-changes.txt:1"]);
    assert.equal(await page.locator(".agentBanner").count(), 0);
  }
  // Who asks about another project in the same window hears nothing of it.
  const elsewhere = join(root, "elsewhere");
  mkdirSync(elsewhere);
  writeFileSync(join(elsewhere, "lib.ts"), "let a = 1;\n");
  const there = reported(({ context: c }) => c.snapshot.exploration_id, null);
  await page.evaluate(async (repo) => {
    const { owner } = await import("/session.js");
    const { exploration_id } = await (await owner("explore", { repo })).json();
    location.hash = `explore=${exploration_id}`;
  }, elsewhere);
  await there;
  assert.equal(agent("context", { repo: elsewhere, view }).not_shown, undefined);
  const back = submitted();
  await page.goBack();
  await back;
  assert.ok(agent("context", { review_id, view }).not_shown);
  await source("submitted version").waitFor();
  // A key pressed after a show whose read failed counts once the show is sent again,
  // or once a daemon that has started again and lost it answers.
  held = undefined;
  const location = { path, lines: [2, 2], quote: "shared line" };
  const compared = (on) =>
    reported(
      ({ context: c }) =>
        c.target?.text === location.quote && (c.snapshot.base_revision === 1) === on,
    );
  for (const [compare, loses, then] of [
    [1, false, false],
    [undefined, true, true],
  ]) {
    const failed = page.waitForResponse((r) => r.status() === 503);
    const refuse = (route) => {
      lost = loses;
      return route.fulfill({ status: 503, body: "{}" });
    };
    await page.route("**/owner/get_review", refuse, { times: 1 });
    agent("show", { review_id, view, compare, locations: [location] });
    await failed;
    const settled = compared(then);
    await page.keyboard.press("d");
    await settled;
  }
  lost = false;
  await page.unrouteAll({ behavior: "wait" });
  const alone = compared(false);
  await page.keyboard.press("d");
  await alone;
}

export async function viewerComparison(page, root, env, rvw, { agent, path }) {
  const { repo, run, mcp } = tools(root, env, rvw);
  const write = (text) => writeFileSync(join(repo, path), `${text}\nshared line\nnext line\n`);
  write("earlier version");
  const { review_id, url } = agent("submit", {
    repo,
    head: "WORKTREE",
    mode: "non_blocking",
    items: [{ path }],
  });
  write("submitted version");
  agent("revise", { review_id, head: "WORKTREE" });
  write("live version");
  const source = (text) => page.locator(".code .source").filter({ hasText: text }).first();
  await viewerVisits(page, root, agent, url, review_id, path);
  const earlier = source("earlier version");
  const compare = page.getByRole("button", { name: "Compare with", exact: true });
  const { view } = mcp("show", { review_id, compare: 1 });
  const press = (key) => page.keyboard.press(key);
  async function comment(body) {
    await press("c");
    const field = page.locator(".blurb textarea");
    await field.fill(body);
    await field.press("Control+Enter");
    await field.waitFor({ state: "detached" });
  }
  async function commentOnEarlier(head) {
    await source(head).waitFor();
    await earlier.waitFor();
    assert.equal((await compare.textContent()).trim(), "Revision 1");
    const context = agent("context", { review_id });
    assert.equal(context.view, view);
    assert.equal(context.compare, 1);
    assert.equal(context.snapshot.base_revision, 1);
    await earlier.hover();
    await comment(head);
  }
  await commentOnEarlier("submitted version");
  // A strip jump has its own side even without a checked range in the file.
  const shared = { path, side: "base", lines: [2, 2], quote: "shared line", body: "Shared base" };
  agent("annotate", { review_id, view, set: "Shared", notes: [shared] });
  // The same words on the other side were reported before.
  const marked = reported(page, shared.quote, shared.side);
  await page.locator(".threadMarks .annotation").click();
  await marked;
  await page.locator(".annotationBox").getByText(shared.body).waitFor();
  await press("Escape");
  const destination = { review_id, view };
  for (const c of [agent("context", destination), mcp("get_context", destination)]) {
    assert.equal(c.target.side, "base");
    assert.equal(c.target.line, 2);
  }
  await comment("From the strip");
  await press("y");
  await page
    .locator('.code.wrap .row.active[data-active="base"]')
    .filter({ hasText: shared.quote })
    .waitFor();
  await press("y");
  await page.locator(".code:not(.wrap) .row.active").waitFor();
  await press("ArrowDown");
  await page.locator('.row.active[data-active="head"]').filter({ hasText: "next line" }).waitFor();
  agent("annotate", { review_id, view, set: "Shared", clear: true });
  await setLayout(page, "Split");
  await page.locator(".code.split .source").first().waitFor();
  await report(
    page,
    () => source("submitted version").click(),
    (c) => c.target?.side === "head",
  );
  await page.mouse.move(5, 5);
  const base = { path, lines: [1, 1], side: "base", quote: "earlier version" };
  const range = (text) => page.locator(".code .range").filter({ hasText: text });
  const chosen = page.locator(".agentPlace.chosen");
  async function checkBase() {
    await range(base.quote).waitFor();
    const { target } = agent("context", { review_id, view });
    assert.equal(target.side, "base");
    assert.equal(target.text, base.quote);
    await comment("From the checked side");
  }
  const sent = reported(page, base.quote);
  mcp("show", { review_id, view, locations: [base] });
  await sent;
  await checkBase();
  mcp("show", {
    review_id,
    view,
    locations: [
      { ...base, reason: "Original label" },
      {
        path: "selection-deletions.txt",
        lines: [3, 3],
        quote: "changed 3",
        reason: "Other file",
      },
      { path, lines: [1, 1], quote: "submitted version", reason: "Updated label" },
    ],
  });
  await page.locator(".agentPlace").first().waitFor();
  await press("F8");
  await chosen.getByText("Original label").waitFor();
  await checkBase();
  await press("F8");
  await range("changed 3").waitFor();
  await press("Alt+ArrowLeft");
  await range(base.quote).waitFor();
  await chosen.getByText("Original label").waitFor();
  await press("Alt+ArrowRight");
  await range("changed 3").waitFor();
  await chosen.getByText("Other file").waitFor();
  await press("F8");
  await range("submitted version").waitFor();
  await page.getByRole("button", { name: "At", exact: true }).click();
  const live = reported(page, "live version");
  await page.locator(".picker .choices button").filter({ hasText: "Working tree" }).click();
  await source("live version").waitFor();
  await live;
  assert.equal(await page.locator(".code .range").count(), 0);
  assert.equal(await chosen.count(), 0);
  const restored = reported(page, "submitted version");
  await press("Alt+ArrowLeft");
  await range("submitted version").waitFor();
  await chosen.getByText("Updated label").waitFor();
  await restored;
  // A comparison or revision chosen while `d` loads wins, and a key pressed after it.
  const { during, asks, quiet, end } = await heldLoads(page);
  const stays = async (name, revision) => {
    await page.locator("footer").getByText(`Revision ${revision}`).waitFor();
    await comparison(page).filter({ hasText: name }).waitFor();
    await quiet();
    assert.equal((await compare.textContent()).trim(), name);
  };
  const pick = (revision) => () =>
    page.getByLabel("Revision", { exact: true }).selectOption(revision);
  const both = [base, { path, lines: [2, 2], quote: "shared line" }];
  await during(
    "d",
    asks(() => agent("show", { review_id, view, compare: 1, title: "Both", locations: both })),
  );
  await stays("Revision 1", 2);
  // The bar says so when an agent has chosen it, too.
  await page
    .getByRole("button", { name: "What changed since revision 1 · Back to the whole review" })
    .waitFor();
  await press("d");
  await stays("None", 2);
  await during("d", asks(pick("1")));
  await stays("None", 1);
  await during(pick("2"), "d");
  await stays("Revision 1", 2);
  // The button says what was chosen before it has loaded.
  await press("d");
  await stays("None", 2);
  // A layout chosen in between stays when the comparison is chosen again.
  const button = (name) => page.getByRole("button", { name, exact: true });
  const previous = () => button("What changed since revision 1").click();
  await during(
    previous,
    () => compare.filter({ hasText: "Revision 1" }).waitFor(),
    () => setLayout(page, "New only"),
    asks(previous),
  );
  await stays("Revision 1", 2);
  await layout(page, "New only").waitFor();
  await end();
  await change(page, "viewer.revisions_in_bar");
  await page.getByLabel("Revision", { exact: true }).waitFor({ state: "detached" });
  await setLayout(page, "Split");
  // A show loses to a step of the reader that the daemon hears of later.
  await report(
    page,
    () => source("next line").click(),
    (c) => c.target?.text === "next line",
  );
  // After the held loads, because the page reads the review again for a comment.
  run(["show", "--review", review_id, "--at", "working-tree"]);
  await commentOnEarlier("live version");
  const threads = agent("wait", { reviews: [review_id] })
    .events.filter((e) => e.type === "thread.created")
    .map((e) => e.thread);
  assert.equal(threads.length, 5);
  for (const [index, thread] of threads.entries()) {
    const expected = index === 1 ? shared : base;
    assert.equal(thread.revision, 1);
    assert.equal(thread.original.quote, expected.quote);
    assert.deepEqual(thread.original.data, {
      path,
      side: "head",
      lines: expected.lines,
      columns: null,
    });
  }
  agent("withdraw", { review_id });
}

function openingFixture(root, order) {
  const repo = join(root, order);
  mkdirSync(repo);
  writeFileSync(join(repo, "a.txt"), "Default file\n");
  writeFileSync(join(repo, "mid.txt"), "Reader pick\n");
  writeFileSync(join(repo, "z.txt"), "First line\nChecked line\n");
  const location = { path: "z.txt", lines: [2, 2], quote: "Checked line", reason: "Read Z" };
  return { repo, location };
}

export async function desktopOverlap(page, root, env, rvw, { agent, path }) {
  const { repo, mcp } = tools(root, env, rvw);
  const submit = () =>
    agent("submit", {
      repo,
      head: "HEAD",
      base: "HEAD~1",
      mode: "non_blocking",
      items: [{ path }],
    }).review_id;
  const earlier = submit();
  const later = submit();
  const show = (call, review_id, n) =>
    call("show", {
      review_id,
      locations: [{ path, lines: [n + 4, n + 4], quote: `label ${n}`, reason: "Read here" }],
    });

  // Keep the first document in startup until the second launch replaces it.
  const hold = await page.addInitScript(() => {
    const original = window.fetch;
    window.fetch = async (...args) => {
      const response = await original(...args);
      if (response.url.endsWith("/owner/viewer_start")) return new Promise(() => {});
      return response;
    };
  });
  const started = page.waitForResponse((r) => r.url().endsWith("/owner/viewer_start") && r.ok());
  const first = show(agent, earlier, 1005);
  assert.equal(first.opening, true);
  await started;
  await hold.dispose();

  async function delivered(call, review_id, n, opening) {
    const text = `label ${n}`;
    const ready = reported(page, text);
    const result = show(call, review_id, n);
    assert.equal(result.opening, opening);
    assert.equal(result.locations[0].status, "found");
    await ready;
    await page.locator(".row.active .source").filter({ hasText: text }).first().waitFor();
    const context = agent("context", { review_id, view: result.view });
    assert.equal(context.target.text, text);
    return result.view;
  }
  const second = await delivered(mcp, later, 1006, true);
  assert.throws(
    () => agent("context", { review_id: earlier, view: first.view }),
    (error) => error.status === 2 && /no longer showing/.test(error.stdout),
  );
  assert.equal(await delivered(agent, later, 1007, false), second);
  assert.notEqual(await delivered(mcp, earlier, 1008, true), first.view);
  for (const review_id of [earlier, later]) agent("withdraw", { review_id });
}

// Both system openers return before either browser reads its launch file.
async function overlappingLaunches(browser, root, env, agent, mcp) {
  const launch = (name, show, line, quote) => {
    const { repo, location } = openingFixture(root, name);
    const result = show("show", { repo, locations: [{ ...location, lines: [line, line], quote }] });
    assert.equal(result.opening, true);
    return { repo, view: result.view, file: readFileSync(join(env.HOME, "launch"), "utf8") };
  };
  const first = launch("earlier", agent, 2, "Checked line");
  const second = launch("later", mcp, 1, "First line");
  const context = await browser.newContext();
  context.setDefaultTimeout(5000);
  try {
    const open = async ({ file }, text) => {
      const page = await context.newPage();
      await Promise.all([
        reported(page, text),
        page.goto(pathToFileURL(file).href, { waitUntil: "commit" }),
      ]);
      await page.locator(".row.active").filter({ hasText: text }).waitFor();
      return page;
    };
    const other = await open(second, "First line");
    const page = await open(first, "Checked line");
    const { repo, view } = first;
    const location = { path: "mid.txt", lines: [1, 1], quote: "Reader pick", reason: "Next" };
    const moved = reported(page, location.quote);
    assert.equal(mcp("show", { repo, locations: [location] }).view, view);
    await moved;
    await page.locator(".row.active").filter({ hasText: location.quote }).waitFor();
    assert.equal(agent("context", { repo, view }).target.text, location.quote);
    assert.equal(
      mcp("get_context", { repo: second.repo, view: second.view }).target.text,
      "First line",
    );
    await other.locator(".row.active").filter({ hasText: "First line" }).waitFor();
  } finally {
    await context.close();
  }
}

// A show can open a window before the explorer has chosen its default file.
export async function openingShow(browser, root, env, rvw, { agent }) {
  const { mcp } = tools(root, env, rvw);
  await overlappingLaunches(browser, root, env, agent, mcp);
  await openingDelivery(browser, root, env, agent, mcp);
  await openingKey(browser, root, env, agent);
  for (const order of ["tree first", "open first", "reader click"]) {
    const { repo, location } = openingFixture(root, order);
    const files = { include: "txt$" };
    const show = order === "open first" ? mcp : agent;
    const result = show("show", { repo, locations: [location], files });
    assert.equal(result.opening, true);
    assert.equal(result.locations[0].status, "found");
    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    const tree = Promise.withResolvers();
    const open = Promise.withResolvers();
    let delivered = false;
    try {
      // Let startup load the snapshot. Hold only the open caused by the delivered show.
      await page.route("**/owner/events", async (route) => {
        if (delivered) return route.continue();
        const response = await route.fetch();
        delivered = !!(await response.json()).show;
        await route.fulfill({ response });
      });
      await page.route("**/owner/file_tree", async (route) => {
        await tree.promise;
        await route.continue();
      });
      await page.route("**/owner/get_exploration", async (route) => {
        if (delivered) await open.promise;
        await route.continue();
      });
      const file = readFileSync(join(env.HOME, "launch"), "utf8");
      await Promise.all([
        page.waitForRequest((r) => delivered && r.url().endsWith("/owner/get_exploration")),
        page.goto(pathToFileURL(file).href, { waitUntil: "commit" }),
      ]);
      const manual = order === "reader click";
      if (order !== "open first") {
        tree.resolve();
        await page.getByRole("treeitem", { name: "z.txt" }).waitFor();
        if (manual) {
          // Even a click on the requested path supersedes the checked jump.
          await page.getByRole("treeitem", { name: "z.txt" }).click();
          await page.locator(".row.active").filter({ hasText: "First line" }).waitFor();
        }
      }
      const settled = page.waitForResponse((r) => {
        if (!r.url().endsWith("/owner/viewer_state") || !r.ok()) return false;
        const { ack, context } = r.request().postDataJSON();
        return ack > 0 && !!context.target;
      });
      open.resolve();
      const response = await settled;
      assert.equal(response.request().postDataJSON().context.file, location.path, order);
      tree.resolve();
      await page.locator('.file.current[data-path="z.txt"]').waitFor();
      const text = manual ? "First line" : location.quote;
      const target = { repo, view: result.view };
      for (const c of [agent("context", target), mcp("get_context", target)]) {
        assert.equal(c.file, location.path, order);
        assert.deepEqual(c.target, {
          path: location.path,
          side: "head",
          line: manual ? 1 : 2,
          column: 1,
          text,
        });
        assert.deepEqual(c.files, manual ? {} : files);
      }
      await page.locator(".row.active").filter({ hasText: text }).waitFor();
      assert.equal(
        await page.locator(".agentBanner").getByText(location.reason).count(),
        manual ? 0 : 1,
      );
      assert.equal(await page.locator(".code .range").count(), manual ? 0 : 1);
    } finally {
      tree.resolve();
      open.resolve();
      await page.close();
    }
  }
}

// What the show that opened the window points at comes just after the code. A key
// that the reader pressed in between still counts.
async function openingKey(browser, root, env, agent) {
  const old = { path: "a.txt", side: "base", lines: [1, 1], quote: "Default file" };
  for (const locations of [[old], [old, { path: "z.txt", lines: [1, 1], quote: "First line" }]]) {
    const { repo } = openingFixture(root, `key first ${locations.length}`);
    const git = (...args) => execFileSync("git", args, { cwd: repo, env });
    git("init", "-q");
    git("add", ".");
    git("-c", "user.name=Example", "-c", "user.email=e@example.invalid", "commit", "-qm", "Start");
    writeFileSync(join(repo, "a.txt"), "Changed file\n");
    agent("show", { repo, compare: "HEAD", locations });
    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    const code = Promise.withResolvers();
    const sent = Promise.withResolvers();
    let delivered = false;
    try {
      await page.route("**/owner/events", async (route) => {
        if (delivered) return route.continue();
        const response = await route.fetch();
        delivered = !!(await response.json()).show;
        if (delivered) {
          sent.resolve();
          await code.promise;
        }
        await route.fulfill({ response });
      });
      const file = readFileSync(join(env.HOME, "launch"), "utf8");
      await page.goto(pathToFileURL(file).href, { waitUntil: "commit" });
      await page.locator(".code .row").first().waitFor();
      // A key that comes before the show has left the daemon ends it.
      const late = page.waitForTimeout(10_000).then(() => assert.fail("The show did not come"));
      await Promise.race([sent.promise, late]);
      const loads = await heldLoads(page);
      const list = async () => {
        code.resolve();
        await page.locator(".agentPlace").first().waitFor();
      };
      await loads.during("d", locations.length > 1 ? list : loads.asks(code.resolve));
      await comparison(page).getByText("None").waitFor();
    } finally {
      code.resolve();
      await page.close();
    }
  }
}

// Delay the command itself, before it can start loading the checked file.
async function openingDelivery(browser, root, env, agent, mcp) {
  for (const [order, choice] of [
    ["held", "mid.txt"],
    ["retry", "z.txt"],
    ["retry default", null],
    ["context first", "mid.txt"],
  ]) {
    const { repo, location } = openingFixture(root, order);
    const files = { include: "^z" };
    const contextFirst = order === "context first";
    const result = contextFirst
      ? mcp("get_context", { repo })
      : agent("show", { repo, locations: [location], files });
    assert.equal(result.opening, true);
    const handle = { repo, view: result.view };
    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    const release = Promise.withResolvers();
    const acknowledged = (seq) =>
      page.waitForResponse((r) => {
        if (!r.url().endsWith("/owner/viewer_state") || !r.ok()) return false;
        const { ack, context } = r.request().postDataJSON();
        return ack === seq && !!context.target;
      });
    try {
      let intercepted = false;
      await page.route("**/owner/events", async (route) => {
        if (intercepted) return route.continue();
        const response = await route.fetch();
        if ((await response.json()).show) {
          intercepted = true;
          await release.promise;
          if (order.startsWith("retry")) return route.abort();
        }
        await route.fulfill({ response });
      });
      const file = readFileSync(join(env.HOME, "launch"), "utf8");
      await page.goto(pathToFileURL(file).href, { waitUntil: "commit" });
      await page.locator(".row.active").filter({ hasText: "Default file" }).waitFor();
      if (choice) {
        const clicked = reported(page, choice === "z.txt" ? "First line" : "Reader pick");
        await page.getByRole("treeitem", { name: choice, exact: true }).click();
        await clicked;
      }
      const first = acknowledged(1);
      // A window opened by get_context also receives sequence one, after the click.
      if (contextFirst) mcp("show", { ...handle, locations: [location], files });
      const cancelled = choice && !contextFirst;
      const next = () => {
        const complete = acknowledged(2);
        mcp("show", {
          ...handle,
          locations: [{ ...location, reason: "Fresh request" }],
          files: { exclude: "^a" },
        });
        return complete;
      };
      // Queue a second command behind a lost delivery, or send it after cancellation.
      const queued = order === "retry" ? next() : undefined;
      release.resolve();
      const { context } = (await first).request().postDataJSON();
      assert.equal(intercepted, true);
      assert.equal(context.file, cancelled ? choice : location.path, order);
      assert.equal(context.target.line, cancelled ? 1 : 2, order);
      assert.deepEqual(context.files, cancelled ? {} : files);
      if (cancelled) {
        if (!queued) assert.equal(await page.locator(".agentBanner, .code .range").count(), 0);
        await (queued ?? next());
      }
      const reason = cancelled ? "Fresh request" : location.reason;
      await page.locator(".agentBanner").getByText(reason).waitFor();
      await page.locator(".row.active").filter({ hasText: location.quote }).waitFor();
      for (const c of [agent("context", handle), mcp("get_context", handle)]) {
        assert.equal(c.target.text, location.quote);
        assert.deepEqual(c.files, cancelled ? { exclude: "^a" } : files);
      }
    } finally {
      release.resolve();
      await page.close();
    }
  }
}

// Fail requests before the first command can arrive, with healthy event polls.
async function startupRecovery(browser, env, agent, mcp, repo, path) {
  for (const endpoint of [
    "get_exploration",
    "get_review",
    "viewer_start",
    "viewer_state",
    "persistent load",
    "persistent registration",
  ]) {
    const { review_id } = agent("submit", {
      repo,
      head: "HEAD",
      base: "HEAD~1",
      mode: "non_blocking",
      items: [{ path }],
    });
    const first = agent("show", {
      review_id,
      ...(endpoint === "get_exploration" ? { compare: "none" } : {}),
      locations: [{ path, lines: [9, 9], quote: "label 5\n", reason: "Read five" }],
      files: { include: "labels" },
    });
    assert.equal(first.opening, true);
    const page = await browser.newPage();
    page.setDefaultTimeout(6000);
    const persistent = endpoint.startsWith("persistent");
    const action =
      endpoint === "persistent registration"
        ? "viewer_state"
        : persistent
          ? "get_review"
          : endpoint;
    let attempts = 0;
    try {
      await page.route(`**/owner/${action}`, (route) => {
        if (++attempts <= 3 || persistent) return route.abort("connectionreset");
        return route.continue();
      });
      const file = readFileSync(join(env.HOME, "launch"), "utf8");
      // The retries come first, and have a time of their own.
      let seen = 0;
      const retried = page.waitForRequest(
        (r) => r.url().endsWith(`/owner/${action}`) && ++seen === 4,
      );
      const ready = retried.then(() =>
        persistent
          ? page.waitForResponse((r) => r.url().endsWith("/owner/viewer_close") && r.ok())
          : reported(page, "label 5"),
      );
      await Promise.all([ready, page.goto(pathToFileURL(file).href, { waitUntil: "commit" })]);
      if (persistent) {
        assert.equal(attempts, 4, endpoint);
        await page.locator(".messages").getByText("Failed to fetch").waitFor();
      } else {
        assert.ok(attempts >= 4, endpoint);
        await page.locator(".agentBanner").getByText("Read five").waitFor();
      }
      const settled = !persistent && reported(page, "label 7");
      const next = mcp("show", {
        review_id,
        locations: [{ path, lines: [11, 11], quote: "label 7\n", reason: "Read seven" }],
        files: { exclude: "never" },
      });
      assert.equal(next.locations[0].status, "found");
      assert.equal(next.opening, persistent);
      if (persistent) {
        assert.notEqual(next.view, first.view);
        continue;
      }
      assert.equal(next.view, first.view);
      await settled;
      await page.locator(".agentBanner").getByText("Read seven").waitFor();
      await page
        .locator(".row.active .source")
        .filter({ hasText: /^label 7$/ })
        .waitFor();
      for (const c of [agent("context", { review_id }), mcp("get_context", { review_id })]) {
        assert.equal(c.target.text, "label 7");
        assert.equal(c.target.line, 11);
        assert.deepEqual(c.files, { include: "labels", exclude: "never" });
      }
    } finally {
      await page.close();
      agent("withdraw", { review_id });
    }
  }
}

// A review normally opens at the submission. Here the first show picked a
// different comparison and later shows were queued before the first ack.
async function openingComparison(browser, env, agent, mcp, repo, path) {
  const { review_id } = agent("submit", {
    repo,
    head: "HEAD",
    base: "HEAD~1",
    mode: "non_blocking",
    items: [{ path }],
  });
  const first = agent("show", {
    review_id,
    compare: "none",
    locations: [{ path, lines: [9, 9], quote: "label 5\n", reason: "Initial jump" }],
    files: { include: "labels" },
  });
  assert.equal(first.opening, true);
  assert.equal(first.locations[0].status, "found");
  const handle = { review_id, view: first.view };
  const page = await browser.newPage();
  page.setDefaultTimeout(5000);
  const release = Promise.withResolvers();
  const resume = Promise.withResolvers();
  try {
    let delivered = false;
    await page.route("**/owner/events", async (route) => {
      if (delivered) {
        await resume.promise;
        return route.continue();
      }
      const response = await route.fetch();
      delivered = !!(await response.json()).show;
      if (delivered) await release.promise;
      await route.fulfill({ response });
    });
    const file = readFileSync(join(env.HOME, "launch"), "utf8");
    await Promise.all([
      page.waitForResponse((r) => r.url().endsWith("/owner/opened") && r.ok()),
      page.goto(pathToFileURL(file).href, { waitUntil: "commit" }),
    ]);
    await page.locator(".source").filter({ hasText: "new value" }).first().waitFor();
    const choice = "selection-additions.txt";
    const selected = reported(page, "row 1");
    await page.getByRole("treeitem").filter({ hasText: choice }).first().click();
    await selected;
    mcp("show", { ...handle, files: { exclude: "never" } });
    const next = mcp("show", {
      ...handle,
      at: "HEAD",
      compare: "none",
      locations: [{ path, lines: [11, 11], quote: "label 7\n", reason: "Fresh jump" }],
      files: { contains: "label" },
    });
    assert.equal(next.locations[0].status, "found");
    const cancelled = page.waitForResponse(
      (r) =>
        r.url().endsWith("/owner/viewer_state") && r.ok() && r.request().postDataJSON().ack === 1,
    );
    release.resolve();
    const { context } = (await cancelled).request().postDataJSON();
    assert.equal(context.file, choice);
    assert.deepEqual(context.files, {});
    assert.deepEqual(context.snapshot, first.snapshot);
    assert.equal(await page.locator(".agentBanner, .code .range").count(), 0);
    assert.deepEqual(agent("context", handle).files, { exclude: "never", contains: "label" });
    const settled = reported(page, "label 7");
    resume.resolve();
    await settled;
    await page.locator(".agentBanner").getByText("Fresh jump").waitFor();
    await page
      .locator(".row.active .source")
      .filter({ hasText: /^label 7$/ })
      .waitFor();
    for (const c of [agent("context", handle), mcp("get_context", handle)]) {
      assert.equal(c.compare, "none");
      assert.equal(c.target.text, "label 7");
      assert.equal(c.target.line, 11);
      assert.deepEqual(c.files, { exclude: "never", contains: "label" });
    }
  } finally {
    release.resolve();
    resume.resolve();
    await page.close();
    agent("withdraw", { review_id });
  }
}

// Leave the event stream connected. No further input should be needed to
// deliver the lost position and make this the most recently used window.
async function lostReport(page, agent, mcp, repo, view) {
  const endpoint = "**/owner/viewer_state";
  let dropped = false;
  await page.route(endpoint, (route) => {
    const { context } = route.request().postDataJSON();
    if (!dropped && context.target?.text === "label 5") {
      dropped = true;
      return route.abort("connectionreset");
    }
    return route.continue();
  });
  try {
    await report(
      page,
      () =>
        page
          .locator(".code .source")
          .filter({ hasText: /^label 5$/ })
          .first()
          .hover(),
      (c) => c.target?.text === "label 5",
    );
    assert.equal(dropped, true);
    for (const c of [agent("context", { repo }), mcp("get_context", { repo })]) {
      assert.equal(c.view, view);
      assert.equal(c.target.text, "label 5");
    }
  } finally {
    await page.unroute(endpoint);
  }
}

// Start in an already registered window. Hold the comparison load, then
// queue an inherited comparison and an explicit change behind it.
async function inFlightShows(page, agent, mcp, review, path, scenario) {
  // A reload would keep the comparison of the last scenario, and leave nothing to load.
  await page.goto("about:blank");
  await page.goto(review.items[0].url);
  // Opening the review is nearly all of the time to the report, growing with every
  // slower request. So the line has longer to come, and the report the page timeout after
  // that. It can come before the hover, when the pointer rests there from the last time.
  const line = page.locator(".source").filter({ hasText: /^label 2$/ });
  const [initial] = await Promise.all([
    reported(page, "label 2", undefined, 15000),
    line.first().hover({ timeout: 10000 }),
  ]);
  const { view, context: start } = initial.request().postDataJSON();
  const handle = { review_id: review.review_id, view };
  const cancel = scenario.startsWith("cancel");
  const unavailable = scenario === "unavailable";
  // The file is on the list, so it opens at its first change, if the window compares.
  const top = start.snapshot.exploration_id ? "row 1" : "row 3";
  const release = Promise.withResolvers();
  const resume = Promise.withResolvers();
  const resumePoll = Promise.withResolvers();
  let loads = 0;
  let lost = false;
  const load = "**/owner/get_exploration";
  const state = "**/owner/viewer_state";
  const events = "**/owner/events";
  const ack = (seq) =>
    page.waitForRequest(
      (r) => r.url().endsWith("/owner/viewer_state") && r.postDataJSON().ack === seq,
    );
  try {
    await page.route(load, async (route) => {
      loads++;
      if (loads === 1) await release.promise;
      if (unavailable && !lost) {
        return route.fulfill({
          status: 503,
          json: { error: { message: "Comparison unavailable" } },
        });
      }
      if (
        (scenario === "retry" && loads <= 2) ||
        (scenario === "cancel on reconnect" && loads === 1)
      )
        return route.abort("connectionreset");
      return route.continue();
    });
    // Hold reports so we can inspect the first result before the next move.
    // Lose the first acknowledgement, then lose a reply after delivery.
    await page.route(state, async (route) => {
      const { ack } = route.request().postDataJSON();
      if (ack === 1) await resume.promise;
      if (ack === 1 && !lost) {
        lost = true;
        return route.abort("connectionreset");
      }
      if (ack === 2) {
        await route.fetch();
        return route.abort("connectionreset");
      }
      return route.continue();
    });
    const loading = page.waitForRequest(load);
    const first = agent("show", {
      ...handle,
      compare: "none",
      locations: [{ path, lines: [9, 9], quote: "label 5\n", reason: "Read five" }],
      files: { include: "labels" },
    });
    assert.equal(first.locations[0].status, "found");
    await loading;
    const inherited = mcp("show", { ...handle, files: { exclude: "never" } });
    assert.deepEqual(inherited.snapshot, first.snapshot);
    const next = mcp("show", {
      ...handle,
      at: "HEAD",
      compare: "base",
      locations: [{ path, lines: [11, 11], quote: "label 7\n", reason: "Read seven" }],
      files: { contains: "label" },
    });
    assert.equal(next.locations[0].status, "found");
    assert.notDeepEqual(next.snapshot, first.snapshot);
    const firstAck = ack(1);
    if (scenario === "cancel on reconnect") {
      const reconnect = page.waitForRequest(events);
      await page.route(events, async (route) => {
        await resumePoll.promise;
        return route.continue();
      });
      release.resolve();
      await reconnect;
    }
    if (cancel) {
      const picked = reported(page, top);
      await page
        .getByRole("treeitem")
        .filter({ hasText: "selection-additions.txt" })
        .first()
        .click();
      await picked;
    }
    release.resolve();
    resumePoll.resolve();
    const { context } = (await firstAck).postDataJSON();
    if (cancel || unavailable) {
      assert.deepEqual(context.snapshot, start.snapshot);
      assert.deepEqual(context.files, {});
      assert.equal(context.target.text, cancel ? top : "label 2");
      assert.equal(await page.locator(".agentBanner, .code .range").count(), 0);
      assert.equal(loads, cancel ? 1 : 4);
      if (unavailable) await page.getByText("Comparison unavailable").waitFor();
    } else {
      assert.deepEqual(context.snapshot, first.snapshot);
      assert.deepEqual(context.files, { include: "labels" });
      await page.locator(".agentBanner").getByText("Read five").waitFor();
      await page
        .locator(".row.active .source")
        .filter({ hasText: /^label 5$/ })
        .waitFor();
      assert.equal(loads, 3);
    }
    const secondAck = ack(2);
    resume.resolve();
    const second = (await secondAck).postDataJSON().context;
    assert.deepEqual(second.snapshot, inherited.snapshot);
    assert.deepEqual(second.files, { ...context.files, exclude: "never" });
    await page.waitForResponse((r) => {
      if (!r.url().endsWith("/owner/viewer_state") || !r.ok()) return false;
      const { ack, context } = r.request().postDataJSON();
      return ack === 3 && context.target?.text === "label 7";
    });
    await page.locator(".agentBanner").getByText("Read seven").waitFor();
    await page
      .locator(".row.active .source")
      .filter({ hasText: /^label 7$/ })
      .waitFor();
    for (const c of [agent("context", handle), mcp("get_context", handle)]) {
      assert.deepEqual(c.snapshot, next.snapshot);
      assert.equal(c.target.line, 11);
      assert.equal(c.target.text, "label 7");
      assert.deepEqual(c.files, { ...second.files, contains: "label" });
    }
  } finally {
    release.resolve();
    resume.resolve();
    resumePoll.resolve();
    for (const route of [load, state, events]) await page.unroute(route);
  }
}

// Start a second, independently paired browser. Drop a response carrying a
// command to exercise delivery from the last acknowledgement on reconnect.
export async function viewerWindows(
  browser,
  first,
  root,
  env,
  rvw,
  { agent, path, review },
  phase,
) {
  const { repo, run, mcp } = tools(root, env, rvw);
  const current = agent("context", { repo });
  const second = await browser.newPage();
  second.setDefaultTimeout(5000);
  const review_id = review.review_id;
  const location = { path, lines: [3, 3], quote: "new value", reason: "Retry this stop" };
  try {
    let dropped = false;
    await second.route("**/owner/events", async (route) => {
      if (dropped) return route.continue();
      const response = await route.fetch();
      if ((await response.json()).show) {
        dropped = true;
        return route.abort();
      }
      return route.fulfill({ response });
    });
    const pending = mcp("show", {
      review_id,
      title: "Reconnect",
      compare: "none",
      files: { include: "labels" },
      locations: [location],
    });
    assert.equal(pending.opening, true);
    mcp("show", {
      review_id,
      view: pending.view,
      title: "Next list",
      files: { exclude: "test" },
      locations: [{ ...location, reason: "After reconnect" }],
    });
    const file = readFileSync(join(env.HOME, "launch"), "utf8");
    // Before the first delivery, this new browser loads the client, pairs and
    // opens the review: most of the time to the entry, growing with every
    // slower request. Time it apart from the redelivery, which keeps the page
    // timeout.
    const delivered = second.waitForEvent("requestfailed", {
      predicate: (request) => request.url().endsWith("/owner/events"),
      timeout: 10000,
    });
    await second.goto(pathToFileURL(file).href, { waitUntil: "commit" });
    await delivered;
    assert.equal(dropped, true);
    phase("browser reconnect");
    await second.locator(".locations").getByText("After reconnect").waitFor();
    phase("browser window routing");
    assert.deepEqual(await second.getByLabel("Earlier lists").locator("option").allTextContents(), [
      "Earlier lists",
      "Reconnect",
    ]);
    await second.locator(".filter b").filter({ hasText: "2" }).waitFor();
    await report(second, () =>
      second.locator(".code .source").filter({ hasText: "new value" }).hover(),
    );
    assert.equal(agent("context", { repo }).view, pending.view);
    assert.equal(agent("context", { review_id }).view, pending.view);
    const named = agent("show", {
      repo,
      view: current.view,
      title: "Only here",
      locations: [location],
    });
    assert.equal(named.view, current.view);
    await first.locator(".locations").getByText("Only here").waitFor();
    assert.equal(await second.locator(".locations").getByText("Only here").count(), 0);
    assert.throws(
      () => run(["show", "--view", current.view, "--repo", join(root, "plain"), "--no-filters"]),
      /invalid|Command failed/,
    );
    await first.bringToFront();
    await report(first, () =>
      first.locator(".code .source").filter({ hasText: "new value" }).hover(),
    );
    assert.equal(mcp("get_context", { repo }).view, current.view);
    const prior = await first.locator(".code").evaluate((el) => el.scrollTop);
    agent("annotate", {
      review_id,
      set: "Separate",
      notes: [{ path, lines: [3, 3], quote: "new value", body: "Review only" }],
    });
    await second.locator(".code .annotation").waitFor();
    assert.equal(await first.locator(".annotation").count(), 0);
    assert.equal(await first.locator(".code").evaluate((el) => el.scrollTop), prior);
    await lostReport(second, agent, mcp, repo, pending.view);
    agent("annotate", { review_id, set: "Separate", clear: true });
    await second.locator(".code .annotation").waitFor({ state: "hidden" });
    phase("browser in-flight shows");
    for (const scenario of ["cancel", "retry", "cancel on reconnect", "unavailable"]) {
      await inFlightShows(second, agent, mcp, review, path, scenario);
    }
  } finally {
    await second.close();
  }
  phase("browser startup recovery");
  await startupRecovery(browser, env, agent, mcp, repo, path);
  phase("browser opening comparison");
  await openingComparison(browser, env, agent, mcp, repo, path);
}

// Click the painted range, including when the viewport overlays the canvas.
async function amber(page) {
  const canvas = page.locator(".marks canvas:not(.findMarks)");
  const point = await canvas.evaluate((canvas) => {
    const x = 7;
    const pixels = canvas.getContext("2d").getImageData(x, 0, 1, canvas.height).data;
    for (let y = canvas.height - 1; y >= 0; y--) {
      const [r, g, b] = pixels.subarray(y * 4, y * 4 + 3);
      // One Dark requested-range marker (#e5c07b).
      if (r === 229 && g === 192 && b === 123) return { x, y: y - 1 };
    }
  });
  assert.ok(point);
  await page.locator(".marks").click({ position: point });
}

// A single-row range can fit entirely under a comment or note at either end.
async function overlappingMarks(page, agent, repo) {
  const path = "ranges.txt";
  const text = (line) => `Line ${line}.`;
  writeFileSync(join(repo, path), Array.from({ length: 1200 }, (_, i) => text(i + 1)).join("\n"));
  const lines = [
    [1, 1],
    [1200, 1200],
  ];
  const { review_id, url } = agent("submit", {
    repo,
    head: "WORKTREE",
    mode: "non_blocking",
    items: [{ path, lines }],
  });
  unlinkSync(join(repo, path));
  await page.goto(url);
  await page.locator(".code .range").first().waitFor();
  const strip = page.locator(".marks");
  const height = await strip.evaluate((el) => el.clientHeight);
  const code = page.locator(".code");
  for (const [line] of lines) {
    await code.press(line === 1 ? "Home" : "End");
    await page.locator(`#row-${line - 1}.active`).waitFor();
    await code.press("c");
    const field = page.locator(".blurb textarea");
    await field.fill(`Comment ${line}.`);
    await field.press("Control+Enter");
    await field.waitFor({ state: "detached" });
  }
  agent("annotate", {
    review_id,
    set: "Ranges",
    notes: lines.map(([line]) => ({
      path,
      lines: [line, line],
      quote: text(line),
      body: `Note ${line}.`,
    })),
  });
  for (const [line] of lines) {
    const comment = strip.locator(`.marker[aria-label*="Comment ${line}."]`);
    const note = strip.locator(`.annotation[aria-label*="Note ${line}."]`);
    await comment.waitFor();
    await note.waitFor();
    await strip.click({ position: { x: 7, y: line === 1 ? 2 : height - 2 } });
    await page.locator(`#row-${line - 1}.active`).waitFor();
    assert.equal(await page.locator(".blurb, .annotationBox").count(), 0);
    await comment.click();
    await page
      .locator(".reply")
      .filter({ hasText: `Comment ${line}.` })
      .waitFor();
    await page.keyboard.press("Escape");
    await note.click();
    await page
      .locator(".annotationBox")
      .filter({ hasText: `Note ${line}.` })
      .waitFor();
    await page.keyboard.press("Escape");
  }
  agent("withdraw", { review_id });
}

export async function checkedRanges(page, root, env, rvw, { agent }) {
  const { repo, mcp } = tools(root, env, rvw);
  const path = "selection-offset.txt";
  await overlappingMarks(page, agent, repo);
  const file = join(repo, path);
  const earlier = readFileSync(file, "utf8").replace("stable 800", "total = net");
  writeFileSync(file, earlier);
  const { review_id, url } = agent("submit", {
    repo,
    base: "HEAD",
    head: "WORKTREE",
    mode: "non_blocking",
    items: [{ path }],
  });
  writeFileSync(file, `extra row\n${earlier.replace("total = net", "total = gross")}`);
  agent("revise", {
    review_id,
    head: "WORKTREE",
    items: [
      {
        path,
        lines: [
          [1, 1],
          [701, 701],
        ],
        base_lines: [[700, 700]],
      },
    ],
  });
  const press = (key) => page.keyboard.press(key);
  const ready = reported(page, "extra row");
  await page.goto(url);
  await ready;
  const { view } = agent("context", { review_id });
  const destination = { review_id, view };
  // The last amber mark covers two sides of the same row.
  await report(page, () => amber(page));
  assert.equal(agent("context", destination).target.text, "extra row");
  for (const [layout, compare, side, line, quote] of [
    ["Split", 1, "base", 800, "total = net"],
    ["Split", "base", "head", 801, "total = gross"],
    ["Unified", "base", "base", 700, "stable 700"],
    ["Unified", 1, "head", 721, "stable 720"],
  ]) {
    const body = `${layout} ${compare} ${side}`;
    await setLayout(page, layout);
    const lines = [line, line];
    const shown = reported(page, quote);
    const result = mcp("show", {
      ...destination,
      compare,
      locations: [{ path, side, lines, quote }],
    });
    assert.equal(result.locations[0].status, "found");
    await shown;
    const end = reported(page, "stable 1000");
    await press("End");
    await end;
    await report(
      page,
      () => amber(page),
      (c) => c.target && c.target.text !== "stable 1000",
    );
    for (const c of [agent("context", destination), mcp("get_context", destination)]) {
      assert.equal(c.snapshot.revision, 2);
      assert.equal(c.snapshot.base_revision ?? "base", compare);
      assert.deepEqual(c.target, { path, side, line, column: 1, text: quote }, body);
    }
    await press("c");
    const field = page.locator(".blurb textarea");
    await field.fill(body);
    await field.press("Control+Enter");
    await field.waitFor({ state: "detached" });
    const thread = agent("wait", { reviews: [review_id] }).events.find(
      (e) => e.type === "thread.created" && e.thread.comments[0].body === body,
    ).thread;
    const previous = compare === 1 && side === "base";
    assert.equal(thread.revision, previous ? 1 : 2);
    assert.deepEqual(thread.original.data, {
      path,
      side: previous ? "head" : side,
      lines,
      columns: null,
    });
    assert.equal(thread.original.quote, quote);
  }
  agent("withdraw", { review_id });
}

// Whatever loads, the toolbar shows a layout or comparison as soon as it is chosen.
export async function layoutsWhileLoading(page, root, env, rvw, { agent }) {
  const { repo } = tools(root, env, rvw);
  const path = "selection-changes.txt";
  const { review_id, url } = agent("submit", {
    repo,
    base: "HEAD~1",
    head: "HEAD",
    items: [
      { path: "selection-peek.js" },
      { path: "selection-additions.txt" },
      { id: "slow", path },
      { id: "old", path: "selection-offset.txt", base_lines: [[660, 660]] },
    ],
  });
  await page.goto(url);
  await page.locator(".code .row").first().waitFor();
  const press = (key) => page.keyboard.press(key);
  const on = (name) => showing(page, name).waitFor();
  const against = page.locator('.selector[aria-label="Compare with"]');
  const compared = (yes) => against.filter({ [yes ? "hasNotText" : "hasText"]: "None" }).waitFor();
  let gate = Promise.withResolvers();
  await page.route("**/owner/file_rows", async (route) => {
    await gate.promise;
    await route.continue();
  });
  await routesApply(page);
  const asks = (layout) =>
    page.waitForRequest((r) => {
      const input = r.url().endsWith("/owner/file_rows") && r.postDataJSON();
      return input?.path === path && input.layout === layout;
    });
  // Its rows do not come yet. A choice does not wait for them, and asks for its own.
  await Promise.all([asks("unified"), page.locator('[data-item="slow"] .itemLink').click()]);
  await Promise.all([asks("split"), setLayout(page, "Split")]);
  await on("Split");
  for (const [choose, name] of [
    [() => setLayout(page, "New only"), "New only"],
    [() => setLayout(page, "Unified"), "Unified"],
    [() => setLayout(page, "Changes only"), "Changes only"],
    [() => setLayout(page, "Whole file"), "Whole file"],
    [() => press("u"), "New only"],
    [() => press("z"), "Changes only"],
    [() => press("z"), "Whole file"],
    [() => press("s"), "Split"],
  ]) {
    await choose();
    await on(name);
  }
  // Without the comparison there is no layout to choose.
  for (const yes of [false, true]) {
    await press("d");
    await compared(yes);
    await page.locator(".viewButton").waitFor({ state: yes ? "visible" : "detached" });
  }
  gate.resolve();
  await page.locator(".code.split .row").first().waitFor();
  // The comparison itself is on its way. A key has nothing to act on once it is
  // off, but a button also counts for the next one.
  const loads = await heldLoads(page);
  await loads.during(
    "d",
    () => compared(false),
    () => setLayout(page, "New only"),
    () => on("New only"),
    "s",
    () => on("New only"),
  );
  await page.locator(".viewButton").waitFor({ state: "detached" });
  await loads.during(
    "d",
    () => compared(true),
    () => on("New only"),
    "z",
    () => on("Changes only"),
  );
  await layout(page, "New only").waitFor();
  await layout(page, "Changes only").waitFor();
  // The comparison on screen can be chosen again while it is about to go.
  await loads.during("d", async () => {
    await against.click();
    await page.locator(".picker .choices button").filter({ hasText: "HEAD~1" }).click();
    await compared(true);
  });
  await comparison(page).getByText("HEAD~1").waitFor();
  await loads.end();
  // Only the rows of an old line say which new one it leads to.
  // Without an answer to that, the file still opens.
  for (const [key, chosen, line, status] of [
    ["d", () => compared(false), 310],
    ["u", () => on("New only"), 310],
    ["u", () => on("New only"), 1, 500],
  ]) {
    await page.goto(url);
    await page.locator(".code .row").first().waitFor();
    gate = Promise.withResolvers();
    await page.route("**/owner/file_rows", async (route) => {
      await gate.promise;
      if (status && route.request().postDataJSON().locate) await route.fulfill({ status });
      else await route.continue();
    });
    await routesApply(page);
    await page.locator('[data-item="old"] .itemLink').click();
    await page.locator('[data-item="old"].current').waitFor();
    await press(key);
    await chosen();
    gate.resolve();
    await page.locator("footer").getByText(`head line ${line} `).waitFor();
    await page.unrouteAll({ behavior: "wait" });
  }
  // A comparison that never comes holds up the next item, but not for good.
  await page.goto(url);
  await page.locator(".code .row").first().waitFor();
  await page.route("**/owner/get_review", () => {});
  await routesApply(page);
  const unanswered = page.waitForRequest("**/owner/get_review");
  await press("d");
  await unanswered;
  const second = page.locator(".items .item.current:nth-child(2)");
  await press("j");
  assert.equal(await second.count(), 0);
  await page.evaluate(() => {
    const now = performance.now.bind(performance);
    performance.now = () => now() + 10_000;
  });
  await press("j");
  await second.waitFor();
  await page.locator(".messages").getByText("The comparison took too long.").waitFor();
  await page.unrouteAll({ behavior: "ignoreErrors" });
  // Back to a comparison that does not come either. A step that leads nowhere
  // asks for it again, so that the page ends where the address says.
  await page.locator('[data-item="old"] .itemLink').click();
  await page.locator('[data-item="old"].current').waitFor();
  await page.locator(".code .row").first().waitFor();
  await press("d");
  await compared(false);
  await page.locator("footer").getByText("head line").waitFor();
  await page.route("**/owner/get_review", () => {}, { times: 1 });
  await routesApply(page);
  const back = page.waitForRequest("**/owner/get_review");
  await press("Alt+ArrowLeft");
  await back;
  await page.evaluate(() => {
    const now = performance.now.bind(performance);
    performance.now = () => now() + 10_000;
  });
  await press("j");
  await compared(true);
  await page.unrouteAll({ behavior: "ignoreErrors" });
  // A number past any file is only outside of this one.
  await press("Control+g");
  await page.getByLabel("Line number").fill("9".repeat(20));
  await press("Enter");
  await page.locator(".messages").getByText("Range is outside the file").waitFor();
  // Slow rows are waited for, as long as some come. With all of their requests the
  // rows of `u` take longer than `d` waits for rows that never come.
  await page.goto(url);
  await page.locator(".code .row").first().waitFor();
  await page.route("**/owner/file_rows", async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 900));
    await route.continue();
  });
  await routesApply(page);
  await page.locator('[data-item="old"] .itemLink').click();
  await page.locator('[data-item="old"].current').waitFor();
  await press("u");
  await press("d");
  await compared(false);
  await page.locator("footer").getByText("head line 310 ").waitFor({ timeout: 15000 });
  await page.unrouteAll({ behavior: "wait" });
  // Back leads out of this page, and can fail. The keys go on.
  await page.goto(url);
  await page.locator(".code .row").first().waitFor();
  await page.route(/\/r\/rv_/, (route) => route.abort("aborted"));
  await routesApply(page);
  const failed = page.waitForEvent("requestfailed");
  await press("Alt+ArrowLeft");
  await failed;
  await press("d");
  await comparison(page).getByText("None").waitFor();
  await page.unrouteAll({ behavior: "wait" });
  agent("withdraw", { review_id });
}

// A page that the browser keeps comes back as it was left. Whatever it waited for
// then is over. Playwright turns that cache off, so `open` starts a browser with it.
export async function pagesBroughtBack(open, root, env, rvw, { agent }) {
  const { repo } = tools(root, env, rvw);
  const path = "selection-peek.js";
  const submit = (title, ...paths) =>
    agent("submit", {
      repo,
      base: "HEAD~1",
      head: "HEAD",
      title,
      items: paths.map((path) => ({ path })),
    });
  const first = submit("First page", path);
  const second = submit("Second page", "selection-offset.txt", "selection-additions.txt");
  const config = (...args) => execFileSync(rvw, ["config", ...args], { env, cwd: repo });
  const text = readFileSync(join(repo, path), "utf8");
  execFileSync(rvw, ["open", "--browser"], { env, cwd: repo });
  const browser = await open({ ignoreDefaultArgs: ["--disable-back-forward-cache"] });
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    await page.addInitScript(() =>
      window.addEventListener("pageshow", (e) => {
        window.broughtBack = e.persisted;
      }),
    );
    const file = readFileSync(join(env.HOME, "launch"), "utf8");
    await page.goto(pathToFileURL(file).href, { waitUntil: "commit" });
    await page.locator(".launcher").waitFor();
    const press = (key) => page.keyboard.press(key);
    const rows = () => page.locator(".code .row").first().waitFor();
    const visit = async ({ url }) => {
      await page.goto(url);
      await rows();
    };
    // Goes to the other page and back. It has to be the same page again.
    const returns = async (key, title) => {
      await press(key);
      await page.waitForFunction(
        (title) => window.broughtBack === true && document.title.startsWith(title),
        title,
      );
    };
    const against = (name) => comparison(page).filter({ hasText: name }).waitFor();
    const current = (n) => page.locator(`.items .item.current:nth-child(${n})`).waitFor();
    await visit(first);
    await visit(second);
    // The page was left with the key itself.
    await returns("Alt+ArrowLeft", "First page");
    await returns("Alt+ArrowRight", "Second page");
    await press("s");
    await layout(page, "Split").waitFor();
    await page.locator(".code.split").waitFor();
    assert.equal(await page.title(), "Second page · Review Master");
    // With a comparison on its way, and keys behind it.
    const loads = /\/owner\/(get_review|get_exploration|explore)$/;
    const leaves = async (...keys) => {
      const hold = (route) =>
        route.request().postDataJSON().watching === undefined ? undefined : route.continue();
      await page.route(loads, hold);
      await routesApply(page);
      const asked = page.waitForRequest(loads);
      const [start, ...others] = keys;
      await (typeof start === "string" ? press(start) : start());
      await asked;
      for (const key of others) await press(key);
      await page.goto(first.url, { waitUntil: "commit" });
      await page.unroute(loads, hold);
      await rows();
    };
    await leaves("d", "j", "s");
    await returns("Alt+ArrowLeft", "Second page");
    await against("HEAD~1");
    await layout(page, "Split").waitFor();
    for (const name of ["None", "HEAD~1"]) {
      await press("d");
      await against(name);
    }
    // On its way back to an item of its own: the address already names that one.
    await press("j");
    await current(2);
    await rows();
    await leaves("Alt+ArrowLeft");
    await returns("Alt+ArrowLeft", "Second page");
    await current(1);
    await press("j");
    await current(2);
    // With a Reload.
    config("set", "viewer.refresh_ms=500");
    const id = await page.evaluate(
      async ([repo, path]) => {
        const { owner } = await import("/session.js");
        const input = { path: `${repo}/${path}`, at: "WORKTREE", compare: "HEAD" };
        return (await (await owner("explore", input)).json()).exploration_id;
      },
      [repo, path],
    );
    await visit({ url: new URL(`/#explore=${id}`, second.url).href });
    const title = await page.title();
    // A line on screen, or the page would go on by itself.
    writeFileSync(join(repo, path), text.replace("\n", " // Changed\n"));
    const reload = page.getByRole("button", { name: "Reload", exact: true });
    await reload.waitFor({ timeout: 12000 });
    await leaves(() => reload.click(), "d");
    await returns("Alt+ArrowLeft", title);
    await reload.waitFor();
    await against("HEAD");
    await press("d");
    await against("None");
  } finally {
    await browser.close();
    writeFileSync(join(repo, path), text);
    config("unset", "viewer.refresh_ms");
  }
  for (const { review_id } of [first, second]) agent("withdraw", { review_id });
}

// A page that closes sends all that it has no answer to, and the last choice counts. The
// daemon does nothing meanwhile, as on a busy machine. The window has a process of its
// own, which ends with it. One that lives on would send all requests to the end.
async function lastChoice(page, env, rvw, repo, path) {
  const items = Array.from({ length: 100 }, (_, i) => ({ id: `n${i + 1}`, path, lines: [[1, 1]] }));
  const list = (command, value) => {
    const args = ["reading-list", command, "--session", "author", "--input", "-", "--json"];
    return JSON.parse(execFileSync(rvw, args, { env, cwd: repo, input: JSON.stringify(value) }));
  };
  list("set", { repo, title: "Last", items });
  await page.locator('[data-item="n1"].current').waitFor();
  const daemon = execFileSync("pgrep", ["-f", `^${rvw} serve`], { encoding: "utf8" });
  const pause = (signal) => process.kill(Number(daemon.trim().split("\n")[0]), signal);
  const own = await page
    .context()
    .browser()
    .newContext({ storageState: await page.context().storageState() });
  const other = await own.newPage();
  await other.goto(page.url());
  await other.locator('[data-item="n100"]').waitFor();
  await other.locator(".code .source").first().waitFor();
  pause("SIGSTOP");
  try {
    // Each is ticked, and the first half unticked.
    await other.evaluate(() => {
      const press = (n) => document.querySelector(`[data-item="n${n}"] input`).click();
      for (let n = 1; n <= 100; n++) press(n);
      for (let n = 1; n <= 50; n++) press(n);
    });
    await other.close();
    // Without `keepalive` the browser drops the request in this time.
    await delay(500);
  } finally {
    pause("SIGCONT");
  }
  await page.reload();
  // The untick of n50 comes last.
  await page.locator('.item.read[data-item="n100"]').waitFor();
  await page.locator('.item:not(.read)[data-item="n50"]').waitFor();
  const read = page.locator(".item.read").evaluateAll((all) => all.map((i) => i.dataset.item));
  assert.deepEqual(
    await read,
    items.slice(50).map(({ id }) => id),
  );
  await own.close();

  // More than the browser lets outlive a page. One message says how many were lost. A
  // few long entries, as the page loads the list again for each choice.
  const lines = Array.from({ length: 256 }, (_, i) => [i + 700, i + 700]);
  const large = items.slice(0, 30).map((item, i) => ({ ...item, lines: lines.toSpliced(i, 1) }));
  list("set", { repo, title: "Large", items: large });
  await page.locator('[data-item="n31"]').waitFor({ state: "detached" });
  assert.equal(await page.locator(".item").count(), 30);
  const held = Promise.withResolvers();
  const hold = async (route) => {
    await held.promise;
    await route.continue();
  };
  await page.route("**/owner/check_item", hold, { times: 1 });
  await page.evaluate(() => {
    // The person's own entry of an earlier phase can be there too.
    for (const box of document.querySelectorAll('[data-item^="n"] input')) box.click();
    // As if it went into the browser's cache, from which it comes back.
    dispatchEvent(new Event("pagehide"));
  });
  held.resolve();
  const lost = page.locator(".messages").getByText("not saved, as the page closed");
  await lost.first().waitFor();
  const kept = 30 - Number((await lost.first().textContent()).split(": ")[1]);
  await page.waitForFunction(
    (n) => document.querySelectorAll('.item.read[data-item^="n"]').length === n,
    kept,
  );
  assert.equal(await lost.count(), 1);
  for (let i = 0; i < 2; i++) list("remove", { repo });
}

// Two explanations with the same entry. A tick stays on the list it was made in, also
// when the person goes to another one at once.
async function explanations(page, list, input) {
  const [entry] = input.items;
  const same = { ...input, title: "The same again", items: [entry] };
  const box = page.locator(`[data-item="${entry.id}"]`).getByRole("checkbox");
  const title = page.locator(".listTitle");
  // The top bar names the list beside the repository.
  const shown = (name) =>
    Promise.all(
      [title, page.locator(".top h1")].map((el) => el.getByText(name, { exact: true }).waitFor()),
    );
  const choose = async (name) => {
    await title.click();
    await page.getByRole("menuitemradio", { name }).click();
    await shown(name);
  };
  list("set", same);
  await shown(same.title);
  await box.click();
  // Down goes to the next list, and not to the cross beside this one.
  await title.focus();
  for (const key of ["Enter", "ArrowDown", "Enter"]) await page.keyboard.press(key);
  await shown(input.title);
  assert.equal(await page.locator(".item.read").count(), 0);
  assert.equal(await page.locator(".item").count(), input.items.length);
  await choose(same.title);
  await page.locator(`.read[data-item="${entry.id}"]`).waitFor();
  // Back goes to the list that was open, and the launcher has them all.
  await page.goBack();
  await shown(input.title);
  await page.goto(new URL("/", page.url()).href);
  const row = page.locator(".launcher .entry").filter({ hasText: same.title });
  await row.getByText("1/1 read").waitFor();
  await row.getByRole("button").click();
  await shown(same.title);
  // Another click at the same place removes no other list, and Undo brings all back.
  const total = () => list("get", { repo: input.repo }).lists.length + 1;
  const before = total();
  await title.click();
  const cross = page.getByRole("menuitem", { name: `Remove ${same.title}` });
  const { x, y, width, height } = await cross.boundingBox();
  for (let i = 0; i < 2; i++) await page.mouse.click(x + width / 2, y + height / 2);
  await title.getByText(same.title).waitFor({ state: "detached" });
  await page.mouse.click(x + width / 2, y + height / 2);
  await page.keyboard.press("Escape");
  assert.equal(total(), before - 1);
  const undo = (name) =>
    page
      .locator(".messages .bar")
      .filter({ hasText: `Removed ${name}` })
      .getByRole("button", { name: "Undo" });
  await undo(same.title).click();
  await shown(same.title);
  await page.locator(`.read[data-item="${entry.id}"]`).waitFor();
  // An agent gives it another title, and then takes it away. The newest comes whole.
  const { list_id } = list("get", { repo: input.repo });
  list("set", { ...same, list_id, title: "Renamed", quiet: true });
  await shown("Renamed");
  list("remove", { repo: input.repo, list_id });
  await shown(input.title);
  await undo("Renamed").waitFor();
  assert.equal(await page.locator(".messages").getByText("The list changed.").count(), 0);
  assert.equal(await page.locator(".item").count(), input.items.length);
  await box.click();
  await page.locator(`.read[data-item="${entry.id}"]`).waitFor();
  await box.click();
  await page.locator(".item.read").waitFor({ state: "detached" });
  // An older list stays open with a new version, and when its repository is chosen again.
  await choose("Other");
  const was = page.url();
  const file = join(input.repo, "listed.txt");
  writeFileSync(file, "Listed");
  await page.waitForURL((next) => next.href !== was);
  await shown("Other");
  unlinkSync(file);
  // The launcher begins with a few of many.
  for (let i = 0; i < 4; i++) list("set", { ...same, title: `Many ${i}`, quiet: true });
  await page.goto(new URL("/", page.url()).href);
  const rows = page.locator('.launcher .entry [id*="rl_"]');
  const every = page.getByRole("button", { name: /^All \d+$/ });
  const number = Number((await every.textContent()).slice(4));
  assert.equal(await rows.count(), 5);
  await every.click();
  assert.equal(await rows.count(), number);
  await page.getByRole("button", { name: "Explore thread-test", exact: true }).click();
  await shown("Other");
  await choose(input.title);
  for (let i = 0; i < 4; i++) list("remove", { repo: input.repo });
}

// In a review that shows another version, the lines of an entry are not those on screen.
// The window leaves the entry then, and the reply says the same.
async function entryOfAnotherVersion(page, agent, repo, path, pointed) {
  const noted = { id: "noted", path, lines: [[100, 110]], note: "As submitted" };
  const other = agent("submit", { repo, head: "HEAD", mode: "non_blocking", items: [noted] });
  const of = { review_id: other.review_id };
  await page.goto(other.url);
  const chosen = page.locator('[data-item="noted"].current');
  await chosen.waitFor();
  const inside = (n) => agent("show", { ...of, locations: [{ path, lines: [n, n + 1] }] });
  const told = (ready) =>
    page.waitForResponse(
      (r) =>
        r.url().endsWith("/owner/viewer_state") &&
        r.ok() &&
        ready(r.request().postDataJSON().context),
    );
  const here = () => agent("context", of).entry?.id;
  await saved(here, "noted");
  assert.equal(inside(104).entry.id, "noted");
  await pointed(104, 105);
  assert.equal(await chosen.count(), 1);
  const newer = told((c) => c.snapshot.exploration_id && c.entry?.id === "noted");
  agent("show", { ...of, at: "working-tree" });
  await newer;
  const left = told((c) => c.entry === undefined && c.file === path);
  const gone = inside(106);
  assert.deepEqual([gone.entry, gone.note], [null, null]);
  await left;
  await chosen.waitFor({ state: "detached" });
  assert.equal(here(), undefined);
  agent("withdraw", of);
}

export async function rangeTicks(browser, page, root, env, rvw, { agent }, phase) {
  const { repo } = tools(root, env, rvw);
  const path = "selection-offset.txt";
  const item = {
    id: "many",
    path,
    lines: [
      [1, 1],
      [100, 101],
    ],
    base_lines: [[700, 700]],
  };
  const items = [item, { id: "last", path, lines: [[300, 300]] }];
  const { review_id, url } = agent("submit", { repo, base: "HEAD", head: "WORKTREE", items });
  await page.goto(url);
  const row = (tab, name) =>
    tab.locator(".items .rangeRow").filter({ hasText: new RegExp(`^${name}(Base)?$`) });
  const box = (tab, name) => row(tab, name).getByRole("checkbox");
  const whole = (tab) => tab.locator('[data-item="many"]').getByRole("checkbox");
  const count = (tab, value) => tab.locator(".items .fold").getByText(value).waitFor();
  const at = (tab, value) => tab.locator(".banner").filter({ hasText: value }).waitFor();
  const ticked = (items) =>
    items.flatMap((i) => i.progress?.ranges ?? []).filter((r) => r.read).length;

  const marked = (name) =>
    page.locator(".items .rangeRow.current").filter({ hasText: name }).waitFor();

  await page.locator(".code:focus .source").first().waitFor();
  await marked("1");
  // The entry's name has its ranges, also while they are listed below it.
  const entry = page.locator('.itemLink[aria-current="true"]');
  await entry.filter({ hasText: "−700 · 1, 100–101" }).waitFor();
  // The key's default gives way to a command that the person gave it.
  const config = (...args) => execFileSync(rvw, ["config", ...args], { env, cwd: repo });
  config("set", 'shortcuts.new_side=["Shift-x"]');
  await page.locator(".menu kbd").getByText("Shift-x").waitFor({ state: "attached" });
  await page.keyboard.press("Shift+X");
  await showing(page, "New only").waitFor();
  config("unset", "shortcuts.new_side");
  await page.locator(".menu kbd").getByText("Shift-x").waitFor({ state: "detached" });
  await page.keyboard.press("u");
  await showing(page, "Unified").waitFor();
  await marked("1");
  await count(page, "0/3");
  // Before any move the key ticks the first range, and pressing it again changes nothing.
  for (let i = 0; i < 2; i++) await page.keyboard.press("Shift+X");
  await count(page, "1/3");
  await box(page, "1").click();
  await count(page, "0/3");
  // A tick that is taken away stays away, also if the page goes before the daemon has
  // answered the tick itself.
  const read = () => ticked(agent("status", { review_id }).revision.items);
  const answered = Promise.withResolvers();
  const slow = async (route) => {
    const response = await route.fetch();
    await answered.promise;
    await route.fulfill({ response }).catch(() => {});
  };
  await saved(read, 0);
  await page.route("**/owner/check_range", slow, { times: 1 });
  await box(page, "1").click();
  await count(page, "1/3");
  await saved(read, 1);
  await box(page, "1").click();
  await count(page, "0/3");
  await page.reload();
  answered.resolve();
  await saved(read, 0);
  await page.locator(".code:focus .source").first().waitFor();
  await count(page, "0/3");
  // Going to a range marks it as current and ticks nothing.
  await row(page, "100–101").getByRole("button").click();
  await at(page, "Range 2 of 3");
  await marked("100–101");
  await count(page, "0/3");
  // Without the comparison the reader is still at that range, and the key ticks it.
  await page.keyboard.press("d");
  await at(page, "Range 2 of 2");
  await marked("100–101");
  await page.keyboard.press("Shift+X");
  await count(page, "1/3");
  await box(page, "100–101").click();
  await count(page, "0/3");
  // Until its rows are there the code cannot take the focus from the box.
  await page.locator(".code .row").first().waitFor();
  await page.locator(".code").focus();
  await page.keyboard.press("d");
  await at(page, "Range 2 of 3");
  // A base range is not there meanwhile, so the key has nothing to tick.
  await row(page, "700").getByRole("button").click();
  await at(page, "Range 3 of 3");
  await page.locator("footer").getByText("base line 700").waitFor();
  await page.keyboard.press("d");
  await page.locator("footer").getByText("head line").waitFor();
  await page.keyboard.press("Shift+X");
  await count(page, "0/3");
  await page.keyboard.press("d");
  await at(page, "Range 3 of 3");
  await marked("700");
  // New only gives way to Split for an old line. Choosing it again hides the
  // range and says so, also after a reload.
  const code = page.locator(".code");
  for (const key of ["u", "z"]) {
    await code.focus();
    await page.keyboard.press(key);
    await at(page, "Range 3 of 3 · base line 700 · hidden");
    await page.reload();
    await at(page, "Range 3 of 3 · base line 700 · hidden");
    await showing(page, "New only").waitFor();
  }
  await showing(page, "Changes only").waitFor();
  // Another comparison of the file leaves it hidden, and a step to it shows it.
  await page.keyboard.press("d");
  await comparison(page).getByText("None").waitFor();
  await page.keyboard.press("d");
  await at(page, "Range 3 of 3 · base line 700 · hidden");
  await page.keyboard.press("Shift+K");
  await at(page, "Range 2 of 3");
  await page.keyboard.press("Shift+J");
  await at(page, "Range 3 of 3 · base line 700 · Split for old lines");
  await code.focus();
  await page.keyboard.press("d");
  await page.getByText("Split for old lines").waitFor({ state: "detached" });
  await page.keyboard.press("d");
  await at(page, "Split for old lines");
  await page.keyboard.press("u");
  await at(page, "hidden");
  // A comment on the old side of a changed line is on its new version.
  const old = { path, side: "base", lines: [800, 800], quote: "stable 800", body: "The old total" };
  const set = { review_id, set: "Old", notes: [old] };
  agent("annotate", set);
  await page.locator(".threadMarks .annotation").click();
  await page.locator(".annotationBox").getByText("The old total").waitFor();
  await page.keyboard.press("Escape");
  await page.locator('.row[aria-label*="total = gross"] .marker.annotation').click();
  await page.locator(".annotationBox").getByText("The old total").waitFor();
  await page.keyboard.press("Escape");
  agent("annotate", { ...set, notes: undefined, clear: true });
  // The first click on its box shows it, and the second one ticks it.
  await box(page, "700").click();
  await page.locator(".messages").getByText("Showing the old lines.").waitFor();
  await at(page, "Range 3 of 3 · base line 700 · Split for old lines");
  await page.locator(".code.split .currentRange").waitFor();
  await count(page, "0/3");
  await box(page, "700").click();
  await count(page, "1/3");
  await box(page, "700").click();
  await count(page, "0/3");
  // A new line brings New only back.
  await row(page, "1").getByRole("button").click();
  await page.locator(".code:not(.split) .currentRange").waitFor();
  assert.equal(await page.getByText("Split for old lines").count(), 0);
  await row(page, "700").getByRole("button").click();
  await code.focus();
  await page.keyboard.press("s");
  await at(page, "Range 3 of 3");
  await marked("700");
  // It is second in a snapshot whose file is too short for the range before it.
  const file = join(repo, path);
  const text = readFileSync(file, "utf8");
  writeFileSync(file, text.split("\n").slice(0, 50).join("\n"));
  await page.locator('.selector[aria-label="At"]').click();
  await page.locator(".picker button").filter({ hasText: "Working tree" }).click();
  await at(page, "Range 2 of 2 · base line 700");
  writeFileSync(file, text);
  await page.goto(url);
  await row(page, "100–101").getByRole("button").click();
  await at(page, "Range 2 of 3");
  // Tab reaches the box, Space ticks it and the focus stays there.
  await whole(page).focus();
  for (let i = 0; i < 3; i++) await page.keyboard.press("Tab");
  await page.keyboard.press("Space");
  await count(page, "1/3");
  assert.equal(await box(page, "1").evaluate((el) => el === document.activeElement), true);
  assert.equal(await box(page, "1").isChecked(), true);
  assert.equal(await whole(page).evaluate((el) => el.indeterminate), true);
  await page.locator(".progress").filter({ hasText: "0/2" }).waitFor();

  await saved(() => ticked(agent("status", { review_id }).revision.items), 1);
  execFileSync(rvw, ["open", "--browser", review_id], { env, cwd: repo });
  const second = await browser.newPage();
  second.setDefaultTimeout(5000);
  try {
    // Opening the review again takes up the first unticked range.
    const file = readFileSync(join(env.HOME, "launch"), "utf8");
    await second.goto(pathToFileURL(file).href, { waitUntil: "commit" });
    await at(second, "Range 2 of 3");
    await count(second, "1/3");
    await second.keyboard.press("Shift+X");
    await count(second, "2/3");
    await count(page, "2/3");
    // The page still shows the old list when it sends this tick.
    await page.route(
      "**/owner/check_range",
      async (route) => {
        const lines = [
          [1, 1],
          [90, 101],
        ];
        agent("amend", { review_id, revision: 1, items: [{ ...item, lines }, items[1]] });
        await route.continue();
      },
      { times: 1 },
    );
    await box(page, "1").click();
    await page.locator(".messages").getByText("The item now points somewhere else").waitFor();
    // The reader was at 100–101, which is gone.
    await page.locator(".items .item.current").waitFor({ state: "detached" });
    await count(page, "0/3");
    agent("amend", { review_id, revision: 1, items });
    await row(page, "100–101").waitFor();
    await count(page, "0/3");
    for (const name of ["1", "100–101", "700"]) await box(page, name).click();
    await count(page, "3/3");
    for (const tab of [page, second]) {
      await tab.locator('[data-item="many"].read').waitFor();
      await tab.locator(".progress").filter({ hasText: "1/2" }).waitFor();
    }
    await whole(second).click();
    await count(page, "0/3");
    // A press does nothing once another range has taken the row under it.
    const amend = (first) => {
      const lines = [first, item.lines[1]];
      agent("amend", { review_id, revision: 1, items: [{ ...item, lines }, items[1]] });
    };
    await box(page, "1").hover();
    await page.mouse.down();
    amend([9, 9]);
    await row(page, "9").waitFor();
    // The reader's own range is still there, and with it the place in the list.
    await marked("100–101");
    await page.mouse.up();
    assert.equal(await box(page, "9").isChecked(), false);
    await box(page, "9").focus();
    await page.keyboard.down("Space");
    amend([1, 1]);
    await row(page, "1").waitFor();
    await page.keyboard.down("Space");
    await page.keyboard.up("Space");
    assert.equal(await box(page, "1").isChecked(), false);
    await count(page, "0/3");
    // Nor does it clear what another window ticked meanwhile.
    await box(page, "1").hover();
    await page.mouse.down();
    await box(second, "1").click();
    await count(page, "1/3");
    await page.mouse.up();
    assert.equal(await box(page, "1").isChecked(), true);
    await box(page, "1").click();
    await count(page, "0/3");
    // The open code only takes over the marks. A comment being written stays.
    await page.locator(".code").focus();
    await page.keyboard.press("c");
    const comment = page.locator(".blurb textarea");
    await comment.fill("Which label?");
    const mark = page.locator('.code .row[aria-label^="head line 104,"] .cell.range');
    amend([104, 104]);
    await mark.waitFor();
    await marked("100–101");
    assert.equal(await comment.inputValue(), "Which label?");
    await comment.fill("");
    await page.keyboard.press("Escape");
    amend([1, 1]);
    await mark.waitFor({ state: "detached" });
    // An item opened from the list has a place without a chosen range. It stays the
    // reader's, whatever comes before it or around it.
    const lines = (...lines) =>
      agent("amend", { review_id, revision: 1, items: [{ ...item, lines }, items[1]] });
    lines([100, 101]);
    await row(page, "1").waitFor({ state: "detached" });
    for (const id of ["last", "many"]) await page.locator(`[data-item="${id}"] .itemLink`).click();
    await marked("100–101");
    // What is open beside the code does not notice.
    const note = { path, lines: [100, 101], quote: "stable 100\nstable 101", body: "A pair" };
    agent("annotate", { review_id, set: "Pairs", notes: [note] });
    await page.locator(".code").focus();
    await page.keyboard.press("Control+f");
    const find = page.locator(".findBar");
    await find.getByLabel("Search in the file").fill("stable 10");
    const match = (n) => find.getByText(`${n} / 12`, { exact: true }).waitFor();
    await match(0);
    await page.keyboard.press("Enter");
    await page.keyboard.press("Enter");
    await match(2);
    await page.locator(".threadMarks .annotation").click();
    const strip = page.locator(".marks canvas").first();
    const drawing = await strip.evaluate((canvas) => canvas.toDataURL());
    const scrolled = await page.locator(".items").evaluateHandle((list) => {
      list.style.maxHeight = "60px";
      list.scrollTop = list.scrollHeight;
      return { list, top: list.scrollTop };
    });
    lines([1, 1], [90, 120], [100, 101]);
    await mark.waitFor();
    await page.waitForFunction(
      (before) => document.querySelector(".marks canvas").toDataURL() !== before,
      drawing,
    );
    await marked("100–101");
    await page.locator(".annotationBox").getByText("A pair").waitFor();
    await page.keyboard.press("Escape");
    await match(2);
    await find.getByLabel("Search in the file").press("Enter");
    await match(3);
    // Rows that came in above the reader can only add to it.
    const [top, now] = await scrolled.evaluate(({ list, top }) => {
      const now = list.scrollTop;
      list.style.maxHeight = "";
      return [top, now];
    });
    assert.ok(top > 0 && now >= top, `the list went from ${top} to ${now}`);
    // Find goes on from another item, also to a line that is not loaded.
    await setLayout(page, "Unified");
    await find.getByLabel("Search in the file").fill("stable 80");
    await find.getByText("0 / 11", { exact: true }).waitFor();
    await page.locator('[data-item="last"] .itemLink').click();
    await page.locator("footer").getByText("head line 300").waitFor();
    await find.getByLabel("Search in the file").press("Enter");
    await page.locator("footer").getByText("base line 800").waitFor();
    await page.locator('[data-item="last"] .itemLink').click();
    await page.locator("footer").getByText("head line 300").waitFor();
    await find.getByText("0 / 11", { exact: true }).waitFor();
    await find.getByLabel("Search in the file").press("Shift+Enter");
    await page
      .locator("footer")
      .getByText(/head line 81\b/)
      .waitFor();
    await page.locator('[data-item="many"] .itemLink').click();
    await page.keyboard.press("Escape");
    // A place that an agent shows in this file is in front of an open note. What
    // it says goes when the reader moves on.
    const place = { path, lines: [150, 150], quote: "stable 150", reason: "Look here" };
    const shown = page.locator(".agentBanner").getByText("Look here");
    await page.locator(".threadMarks .annotation").click();
    await page.locator(".annotationBox").getByText("A pair").waitFor();
    agent("show", { review_id, locations: [place] });
    await shown.waitFor();
    await page.locator(".annotationBox").waitFor({ state: "detached" });
    await code.focus();
    const forms = [".wrap", ":not(.wrap)"];
    if (await page.locator(".code.wrap").count()) forms.reverse();
    for (const form of forms) {
      await page.keyboard.press("y");
      await page.locator(`.code${form} .active`).filter({ hasText: "stable 150" }).waitFor();
    }
    await shown.waitFor();
    await row(page, "100–101").getByRole("button").click();
    await shown.waitFor({ state: "detached" });
    await marked("100–101");
    // A reload before Back has loaded shows where it leads, and then so does Forward.
    const many = page.url();
    await page.locator('[data-item="last"] .itemLink').click();
    await page.locator("footer").getByText("head line 300").waitFor();
    const last = page.url();
    assert.notEqual(last, many);
    // Its entry now has a layout.
    for (let i = 0; i < 2; i++) await page.keyboard.press("s");
    const loading = page.waitForRequest("**/owner/get_review");
    await page.route("**/owner/get_review", () => {});
    await page.keyboard.press("Alt+ArrowLeft");
    await loading;
    await page.unroute("**/owner/get_review");
    await page.reload();
    await marked("100–101");
    assert.equal(page.url(), many);
    // Quick keys end where slow ones do: each acts on what those before it lead to.
    const loads = await heldLoads(page);
    const { during, asks } = loads;
    // The second key also waits for the browser to say where the first one leads.
    await during(() =>
      page.evaluate(() => {
        const press = (init) =>
          document.dispatchEvent(new KeyboardEvent("keydown", { ...init, cancelable: true }));
        press({ key: "ArrowRight", altKey: true });
        press({ key: "s" });
      }),
    );
    for (const again of [true, false]) {
      await page.locator("footer").getByText("head line 300").waitFor();
      assert.equal(page.url(), last);
      await layout(page, "Split").waitFor();
      if (!again) break;
      // The entry has it too.
      await page.goBack();
      await marked("100–101");
      await page.goForward();
    }
    await page.keyboard.press("s");
    // Changes only hides an item's range that nobody chose, and says so. The entry
    // that Forward returned to keeps that.
    await code.focus();
    await page.keyboard.press("z");
    await at(page, "Range 1 of 1 · head line 300 · hidden");
    await page.reload();
    await at(page, "Range 1 of 1 · head line 300 · hidden");
    // So does an item that opens like that.
    await page.locator('[data-item="many"] .itemLink').click();
    await showing(page, "Whole file").waitFor();
    await page.locator(".code .row").first().waitFor();
    await page.keyboard.press("z");
    await page.locator('[data-item="last"] .itemLink').click();
    await at(page, "Range 1 of 1 · head line 300 · hidden");
    await code.focus();
    await page.keyboard.press("z");
    await page.locator('[data-item="many"] .itemLink').click();
    await row(page, "100–101").getByRole("button").click();
    // The range survives opening the file again in any form.
    for (const key of ["y", "y", "s", "s", "z", "z"]) {
      await page.locator(".code").focus();
      await page.keyboard.press(key);
      await page.locator(".code .row").first().waitFor();
      await marked("100–101");
    }
    const compared = (on) =>
      comparison(page)
        .filter({ [on ? "hasNotText" : "hasText"]: "None" })
        .waitFor();
    let sent = 0;
    const again = page.waitForRequest(
      (request) => request.url().endsWith("/owner/get_review") && ++sent === 2,
    );
    // Only the second `u` has a comparison to act on.
    await during("d", "u", "d", "u");
    await again;
    await compared(true);
    await layout(page, "New only").waitFor();
    // Going elsewhere meanwhile keeps the comparison off, and drops a step. An item with
    // old lines needs the comparison.
    await during(
      "d",
      "k",
      asks(() => page.locator('[data-item="last"] .itemLink').click()),
    );
    await compared(false);
    await page.locator('[data-item="last"].current').waitFor();
    const only = (value) => layout(page, value ? "Changes only" : "Whole file").waitFor();
    await page.locator('[data-item="many"] .itemLink').click();
    await page.keyboard.press("z");
    await compared(true);
    await only(true);
    await page.keyboard.press("z");
    await only(false);
    // The entry of the next item never had the comparison.
    await during("d", "j");
    await page.locator('[data-item="last"].current').waitFor();
    await compared(false);
    await page.goBack();
    await page.locator('[data-item="many"].current').waitFor();
    await compared(false);
    await page.goBack();
    await compared(true);
    // Back shows its entry as it was, whatever was on its way before.
    await page.locator('[data-item="last"] .itemLink').click();
    await page.locator('[data-item="last"].current').waitFor();
    await during(
      "d",
      asks(() => page.goBack()),
    );
    await page.locator('[data-item="many"].current').waitFor();
    await page.goForward();
    await page.locator('[data-item="last"].current').waitFor();
    await page.locator('[data-item="many"] .itemLink').click();
    await compared(true);
    await during("d", () => row(page, "100–101").getByRole("button").click());
    await marked("100–101");
    await compared(true);
    // So does a place that an agent shows on the old side.
    const gone = { path, side: "base", lines: [800, 800], quote: "stable 800", reason: "Was here" };
    await during(
      "d",
      asks(() => agent("show", { review_id, compare: "base", locations: [gone] })),
    );
    await loads.quiet();
    await page.locator("footer").getByText("base line 800").waitFor();
    await page.goBack();
    await marked("100–101");
    // A key after the show leaves the comparison, for the same line of the new side.
    // Lines of the open entry would need no load.
    const kept = { path, side: "base", lines: [750, 750], quote: "stable 750", reason: "Here" };
    await saved(() => Number(!agent("context", { review_id }).snapshot.exploration_id), 1);
    await during(() => agent("show", { review_id, locations: [kept] }), "d");
    await compared(false);
    await loads.quiet();
    await page.locator("footer").getByText("head line 751").waitFor();
    await page.goBack();
    await page.locator("footer").getByText("base line 750").waitFor();
    await compared(true);
    await page.goBack();
    await marked("100–101");
    // One that fails is not asked for again.
    const refused = await loads.refuse(async () => {
      await page.keyboard.press("d");
      await page.locator(".messages").getByText("Cannot complete get_review").waitFor();
    });
    assert.equal(refused, 1);
    await loads.end();
    // The base range that the item also has does not end New only.
    await showing(page, "New only").waitFor();
    await page.keyboard.press("u");
    // A reload keeps the range and what is on screen.
    await page.locator(".code .number + .number").first().waitFor();
    let far = await code.evaluate((el) => {
      el.scrollTop = 200 * parseFloat(getComputedStyle(el).lineHeight) + 5;
      return el.scrollTop;
    });
    await page.locator("#row-200 .source").first().waitFor();
    await page.reload();
    const stays = () =>
      page.waitForFunction((far) => document.querySelector(".code")?.scrollTop === far, far);
    await stays();
    await marked("100–101");
    // So do leaving the page and coming back, at the last place and not at the reload's.
    far = await code.evaluate((el) => {
      el.scrollTop += 1000;
      return el.scrollTop;
    });
    await page.goto("about:blank");
    await page.goBack();
    await stays();
    await marked("100–101");
    // A link to the same address opens the place that its entry names.
    const scroll = (top) => code.evaluate((el, top) => el.scrollTo(0, top), top);
    await scroll(0);
    await page.goto(page.url());
    await stays();
    // Forward returns to the last place too, once another entry has loaded.
    far = 400;
    await scroll(far);
    await page.goto("about:blank");
    const here = page.waitForEvent("load");
    // Not at once, because the page has to answer before it goes.
    await page.evaluate(() => void setTimeout(() => history.go(-2)));
    await here;
    await page.locator(".code .row").first().waitFor();
    await page.goForward();
    await stays();
    await page.keyboard.press("Shift+X");
    await count(page, "1/4");
    assert.equal(await box(page, "100–101").isChecked(), true);
    lines([100, 101]);
    await row(page, "100–101").getByRole("button").click();
    await at(page, "Range 1 of 2");
    // Marks that could not be read come once the daemon answers again.
    let asked = 0;
    await page.route("**/owner/file_rows", (route) => {
      if (route.request().postDataJSON().lines?.length === 2) asked++;
      return route.abort();
    });
    lines([100, 101], [104, 104]);
    await page.locator(".messages").getByText("Failed to fetch").waitFor();
    assert.equal(await mark.count(), 0);
    await page.route("**/owner/events", (route) => route.abort(), { times: 1 });
    agent("amend", { review_id, revision: 1, title: "Lost" });
    await page.locator(".messages").getByText("Reconnecting").waitFor();
    // Losing the daemon is no reason to ask again.
    assert.equal(asked, 1);
    await page.unroute("**/owner/file_rows");
    // The next poll is answered when there is something to tell.
    agent("amend", { review_id, revision: 1, title: "Back" });
    await mark.waitFor();
    // A chosen range says its new number, and steps go on from it.
    lines([1, 1], [50, 50], [100, 101]);
    await at(page, "Range 3 of 4");
    await page.keyboard.press("Shift+J");
    await at(page, "Range 4 of 4");
    // Of two ranges on the same lines, the key ticks the one on the reader's side,
    // as soon as the list marks it. The rows around it can still be on their way.
    const rest = Promise.withResolvers();
    await page.route("**/owner/file_rows", async (route) => {
      if (!route.request().postDataJSON().marks) await rest.promise;
      await route.continue();
    });
    const same = { ...item, lines: [item.lines[0], ...item.base_lines] };
    agent("amend", { review_id, revision: 1, items: [same, items[1]] });
    await row(page, "700").nth(1).getByRole("button").click();
    await marked("700Base");
    await page.keyboard.press("Shift+X");
    await count(page, "1/3");
    rest.resolve();
    await page.unrouteAll({ behavior: "wait" });
    assert.equal(await box(page, "700").last().isChecked(), true);
    agent("amend", { review_id, revision: 1, items });
    await row(page, "100–101").waitFor();
    await count(page, "0/3");
    // The list read after a check can arrive once a later tick is already saved.
    const late = Promise.withResolvers();
    let holding = true;
    await page.route("**/owner/get_review", async (route) => {
      const wait = holding;
      const response = await route.fetch();
      if (wait) await late.promise;
      await route.fulfill({ response });
    });
    // The title comes with the list that the page reads after that tick. It comes
    // no other way: what waits for news also waits for the list above.
    await page.route("**/owner/check_range", async (route) => {
      holding = false;
      const response = await route.fetch();
      agent("amend", { review_id, revision: 1, title: "Later" });
      await route.fulfill({ response });
    });
    const check = page.waitForResponse("**/owner/check_item");
    await whole(page).click();
    await check;
    await box(page, "1").click();
    await page.locator(".top h1").filter({ hasText: "Later" }).waitFor();
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => setTimeout(done))));
    assert.equal(await page.locator(".items .fold").textContent(), "2/3");
    late.resolve();
    await page.unrouteAll({ behavior: "wait" });
    await whole(page).click();
    await whole(page).click();
    for (const tab of [page, second]) await count(tab, "0/3");
    // Quick clicks act on what the list shows and are saved in their order.
    for (const [slow, boxes, left] of [
      ["check_item", [whole(page), box(page, "1")], "2/3"],
      ["check_range", [box(page, "1"), whole(page)], "0/3"],
    ]) {
      const sent = Promise.withResolvers();
      const wait = async (route) => {
        await sent.promise;
        await route.continue();
      };
      await page.route(`**/owner/${slow}`, wait, { times: 1 });
      for (const click of boxes) await click.click();
      await count(page, left);
      sent.resolve();
      for (const tab of [page, second]) await count(tab, left);
    }
  } finally {
    await second.close();
  }
  agent("withdraw", { review_id });

  // An amendment leaves a rendered document where the reader scrolled it.
  for (const name of ["guide.md", "other.md"])
    writeFileSync(join(repo, name), "A paragraph.\n\n".repeat(200));
  // Blocks from one line to several times the height of the window.
  const blocks = (i) => [
    `## Part ${i}`,
    "Words of a paragraph. ".repeat(i === 7 ? 900 : 9 * i),
    Array.from({ length: i === 9 ? 150 : i }, (_, n) => `- point ${n}`).join("\n"),
    `\`\`\`js\n${"call();\n".repeat(i === 1 ? 150 : i)}\`\`\``,
    "---",
  ];
  const parts = Array.from({ length: 14 }, (_, i) => blocks(i + 1).join("\n\n"));
  const small = `${"Two lines of text. ".repeat(8)}\n\n- point\n\n`;
  writeFileSync(join(repo, "mixed.md"), `${parts.join("\n\n")}\n\n${small.repeat(20)}`);
  const guide = { id: "guide", path: "guide.md", lines: [[201, 203]] };
  const written = agent("submit", { repo, base: "HEAD", head: "WORKTREE", items: [guide] });
  const amended = (change) =>
    agent("amend", {
      review_id: written.review_id,
      revision: 1,
      items: [{ ...guide, ...change }],
    });
  await page.goto(written.url);
  // Not scrolled, the source is at the lines of the item, also for a comment by key.
  const blurb = page.locator(".blurbTitle").filter({ hasText: "guide.md · head line 201" });
  for (const key of ["m", "c"]) {
    await page.locator(".document p").first().waitFor();
    await page.keyboard.press(key);
    const line = page.locator('.code[aria-label="guide.md"] .row.active');
    await line.waitFor();
    await page.keyboard.press("c");
    await blurb.waitFor();
    assert.ok(
      await line.evaluate((row) => {
        const { top, bottom } = row.closest(".code").getBoundingClientRect();
        const box = row.getBoundingClientRect();
        return box.top >= top && box.bottom <= bottom;
      }),
    );
    await page.keyboard.press("Escape");
    await blurb.waitFor({ state: "detached" });
    await page.keyboard.press("m");
  }
  await page.locator(".document p").first().waitFor();
  const place = await page.locator(".document").evaluateHandle(async (document) => {
    document.scrollTop = 1000;
    // The browser moves it while it draws the blocks there.
    for (let i = 0; i < 6; i++) await new Promise(requestAnimationFrame);
    return { document, block: document.querySelector("p"), top: document.scrollTop };
  });
  const stays = async () =>
    assert.ok(
      await place.evaluate((at) => at.block.isConnected && at.document.scrollTop === at.top),
    );
  const more = [
    [1, 3],
    [201, 203],
  ];
  amended({ lines: more });
  await count(page, "0/2");
  await marked("201–203");
  await stays();
  // Another file is another item, also with the same lines.
  amended({ path: "other.md", lines: more });
  await page.locator(".messages").getByText("The list changed.").waitFor();
  await stays();
  // In the source it is still the later range, though the file opens at what was in view.
  amended({ lines: more });
  await marked("201–203");
  await page.keyboard.press("m");
  await page.locator('.code[aria-label="guide.md"] .source').first().waitFor();
  await marked("201–203");
  // A reload and Back leave it there too, whatever is above and in view.
  const mixed = page.locator('.file[data-path="mixed.md"]');
  await mixed.click();
  await page.locator(".document h2").first().waitFor();
  // Which block is at the top, and how far into it. Scrolling draws blocks, which
  // can move others, so go on until the place holds for a few frames.
  const top = (lines) => {
    const { top } = document.querySelector(".document").getBoundingClientRect();
    const blocks = [...document.querySelectorAll(".document article > *")];
    const block = blocks.find((b) =>
      lines ? b.dataset.lines === lines : b.getBoundingClientRect().bottom > top,
    );
    return [block.dataset.lines, top - block.getBoundingClientRect().top];
  };
  const scrollTo = (tag) =>
    page.evaluate(async (tag) => {
      const doc = document.querySelector(".document");
      for (let still = 0; still < 5; still++) {
        const [longest] = [...document.querySelectorAll(`.document article > ${tag}`)].sort(
          (a, b) => b.textContent.length - a.textContent.length,
        );
        const block = longest?.getBoundingClientRect();
        const by = block
          ? (tag === "pre" ? block.bottom - 200 : block.top + block.height / 2) -
            doc.getBoundingClientRect().top
          : doc.scrollHeight - doc.clientHeight - doc.scrollTop;
        if (Math.abs(by) >= 1) still = 0;
        doc.scrollTop += by;
        await new Promise(requestAnimationFrame);
      }
    }, tag);
  // Blocks around the place are drawn in the first frames, and then it must hold.
  const same = async (place, what, by = 0) => {
    await page.locator(".document h2").first().waitFor({ state: "attached" });
    await page.evaluate(async () => {
      for (let i = 0; i < 6; i++) await new Promise(requestAnimationFrame);
    });
    const [, into] = await page.evaluate(top, place[0]);
    assert.ok(Math.abs(into - place[1] - by) <= 1, `${what}: from ${place[1] + by} to ${into}`);
  };
  let last;
  // The middle of a long paragraph and list, the end of long code with what comes
  // after it, and the end of the document.
  for (const tag of ["p", "ul", "pre", "end"]) {
    await scrollTo(tag);
    last = await page.evaluate(top);
    for (let i = 0; i < 2; i++) {
      await page.reload();
      await same(last, `${tag}, reload ${i + 1}`);
    }
  }
  // Nor do another wrap setting and another comparison move it.
  for (const key of ["y", "d", "y", "d"]) {
    const heading = await page.locator(".document h2").first().elementHandle();
    await page.keyboard.press(key);
    await heading.waitForElementState("hidden");
    await same(last, key);
  }
  const leave = async () => {
    await page.locator('.file[data-path="other.md"]').click();
    await page.locator(".document h2").waitFor({ state: "detached" });
  };
  await leave();
  await page.goBack();
  await page.locator(".document h2").first().waitFor({ state: "attached" });
  await same(last, "Back");
  // It does not pull back a reader who scrolls in the first frame.
  await leave();
  await page.evaluate(
    () =>
      new Promise((done) => {
        new MutationObserver((_, watch) => {
          if (!document.querySelector(".document h2")) return;
          watch.disconnect();
          requestAnimationFrame(() => {
            document.querySelector(".document").scrollTop -= 50;
            done();
          });
        }).observe(document.body, { childList: true, subtree: true });
        history.back();
      }),
  );
  await same(last, "scrolled first", -50);
  // An item with lines stays rendered.
  await page.locator('[data-item="guide"] .itemLink').click();
  await page.locator(".document h2").waitFor({ state: "detached" });
  await page.locator(".document p").first().waitFor();
  await page.reload();
  await page.locator(".document p").first().waitFor();
  agent("withdraw", { review_id: written.review_id });
  for (const name of ["guide.md", "other.md", "mixed.md"]) unlinkSync(join(repo, name));

  // A response waits for the checks made before it, so required reading sees them.
  const policy = (command, value) =>
    execFileSync(rvw, ["config", command, "--repo", ".", value], { env, cwd: repo });
  policy("set", "review.require_read=true");
  try {
    const one = { ...item, base_lines: [], lines: [...item.lines, [300, 300]] };
    const input = { repo, base: "HEAD", head: "WORKTREE", mode: "blocking", items: [one] };
    const required = agent("submit", input);
    await page.goto(required.url);
    const reply = Promise.withResolvers();
    const hold = async (route) => {
      const response = await route.fetch();
      await reply.promise;
      await route.fulfill({ response });
    };
    await page.route("**/owner/check_item", hold, { times: 1 });
    await whole(page).click();
    await box(page, "1").click();
    await page.locator(".progress").filter({ hasText: "0/1" }).waitFor();
    await page.locator(".top .respond").click();
    await page.locator("dialog .option").filter({ hasText: "Approve" }).click();
    await page.getByRole("button", { name: "Record response" }).click();
    reply.resolve();
    await page.locator("dialog").getByText("Read all listed items before answering").waitFor();
    await page.keyboard.press("Escape");
    agent("withdraw", { review_id: required.review_id });
  } finally {
    policy("unset", "review.require_read");
  }

  phase("range ticks of a repository");
  // Its list resumes the same way, whatever its items are called.
  const names = ["constructor", "__proto__"];
  const lines = [...item.lines, [300, 300]];
  const input = { repo, title: "Explore", items: names.map((id) => ({ id, path, lines })) };
  const list = (command, value) =>
    JSON.parse(
      execFileSync(rvw, ["reading-list", command, "--input", "-", "--json"], {
        env: { ...env, RVW_SESSION: "author" },
        cwd: repo,
        input: JSON.stringify(value),
      }),
    );
  const open = async () => {
    await page.goto(new URL("/", url).href);
    await page.getByRole("button", { name: "Explore thread-test", exact: true }).click();
    await page.locator(".startList, .reading").first().waitFor();
  };
  // The repository's list is not part of a review, so it waits in a notice there.
  const wants = page.locator(".messages .bar").filter({ hasText: "author wants to show Explore" });
  const first = page.locator('[data-item="constructor"].current');
  assert.equal(list("set", input).offered, true);
  await wants.waitFor();
  // It is there again after a reload, and the agent still hears that it waits.
  await page.reload();
  await wants.waitFor();
  await saved(() => Number(!!agent("context", { repo }).not_shown?.offered), 1);
  await wants.getByRole("button", { name: "Show", exact: true }).click();
  await first.waitFor();
  await page.locator(".reading h3").getByText("Explore", { exact: true }).waitFor();
  // Whoever explores is at its first entry at once.
  await page.locator('[data-item="__proto__"] .itemLink').click();
  await first.waitFor({ state: "detached" });
  const { opening, offered, not_shown } = list("set", input);
  assert.deepEqual([opening, offered, not_shown], [false, undefined, undefined]);
  await first.waitFor();
  // Lines in the open entry are marked there. Its note stays, and there is no bar if
  // nothing is said about them. The agent has no name.
  const words = ["Why these lines", "are here", "and what", "they do", "for you"].join("\n\n");
  const why = { id: "why", path, lines: [[100, 110]], note: words };
  assert.match(list("set", { ...input, items: [why, ...input.items] }).next, /on screen/);
  const explained = page.locator(".note").getByText("Why these lines");
  await explained.waitFor();
  const unnamed = { ...env, RVW_SESSION: "" };
  const point = (a, b, more) => {
    const locations = JSON.stringify([{ path, lines: [a, b], ...more }]);
    const args = ["show", "--repo", repo, "--locations", locations];
    return JSON.parse(execFileSync(rvw, args, { env: unnamed, cwd: repo }));
  };
  const pointed = (a, b) =>
    page.waitForFunction(
      (lines) =>
        [...document.querySelectorAll(".code .currentRange .number")]
          .map((el) => el.textContent)
          .join() === lines,
      [a, b].join(),
    );
  const bar = page.locator(".agentBanner");
  const said = point(103, 104);
  assert.deepEqual([said.file, said.note, said.entry.id], [path, why.note, why.id]);
  await pointed(103, 104);
  await page.locator('[data-item="why"].current').waitFor();
  assert.ok(await explained.isVisible());
  assert.equal(await bar.count(), 0);
  point(106, 107, { reason: "Look here" });
  await pointed(106, 107);
  await bar.getByText("Look here").waitFor();
  await bar.getByText("An agent", { exact: true }).waitFor();
  assert.ok(await explained.isVisible());
  // A card that is open stays open beside the lines, and one that the person closed
  // stays closed.
  const note = (open) => page.locator(`.noteFrame [aria-expanded="${open}"]`);
  await note(true).click();
  point(103, 104);
  await pointed(103, 104);
  await page.evaluate(async () => {
    for (let i = 0; i < 6; i++) await new Promise(requestAnimationFrame);
  });
  assert.equal(await note(true).count(), 0);
  // Whoever goes to another entry as the show comes stays there, and the reply says so.
  // The daemon has not heard of the click then.
  const heard = Promise.withResolvers();
  const state = "**/owner/viewer_state";
  let ack;
  await page.route(state, async (route) => {
    ack ??= route.request().postDataJSON().ack;
    if (route.request().postDataJSON().ack === ack) await heard.promise;
    await route.continue();
  });
  await page.locator('[data-item="constructor"] .itemLink').click();
  const late = await promisify(execFile)(
    rvw,
    ["show", "--repo", repo, "--locations", JSON.stringify([{ path, lines: [105, 105] }])],
    { env: unnamed, cwd: repo },
  );
  heard.resolve();
  await first.waitFor();
  const { entry: went, not_shown: missed } = JSON.parse(late.stdout);
  assert.deepEqual([went.id, missed.locations], ["constructor", [`${path}:105`]]);
  await page.unroute(state);
  await page.locator('[data-item="why"] .itemLink').click();
  await explained.waitFor();
  // They come into view from under whatever lies over the code.
  const cover = page.locator(".launcher, dialog[open]");
  for (const [i, key] of ["Shift+l", "Control+,", "?"].entries()) {
    await page.locator(".code").focus();
    await page.keyboard.press(key);
    await cover.first().waitFor();
    point(101 + i, 102 + i);
    await cover.first().waitFor({ state: "detached" });
    await pointed(101 + i, 102 + i);
    assert.ok(await explained.isVisible());
  }
  // Outside its lines the entry is left, and the reply says that too.
  assert.equal(point(200, 200).note, null);
  await explained.waitFor({ state: "detached" });
  await bar.getByText("An agent opened this", { exact: true }).waitFor();
  const two = [120, 130].map((n) => ({ path, lines: [n, n] }));
  const both = ["show", "--repo", repo, "--locations", JSON.stringify(two)];
  execFileSync(rvw, both, { env: unnamed, cwd: repo });
  await page.locator(".locationHeader").getByText("An agent", { exact: true }).waitFor();
  await page.getByRole("button", { name: "Close locations" }).click();
  list("set", input);
  await first.waitFor();
  // Entries that are added open at the first of them.
  const extra = { repo, items: [{ id: "more", path, lines: [[300, 300]], section: "More" }] };
  assert.equal(agent("add-items", extra).not_shown, undefined);
  await page.locator('[data-item="more"].current').waitFor();
  // Whoever writes stays there. The daemon goes by what the page has told it.
  const writes = page.waitForResponse((r) => {
    const told = r.url().endsWith("/owner/viewer_state") && r.ok();
    return told && r.request().postDataJSON().writing;
  });
  await page.locator(".source").filter({ hasText: "stable 300" }).hover();
  await page.keyboard.press("c");
  const field = page.locator(".blurb textarea");
  await field.fill("Half");
  await writes;
  assert.equal(list("set", input).offered, true);
  await wants.waitFor();
  assert.equal(await field.inputValue(), "Half");
  assert.equal(await first.count(), 0);
  await field.fill("");
  await page.keyboard.press("Escape");
  await wants.getByLabel("Dismiss").click();
  // A list that opens an entry leaves nothing to select again, and one that does not
  // says so once.
  const lost = page.locator(".messages .bar").filter({ hasText: "The list changed." });
  const other = { repo, title: "Other", items: [{ id: "else", path, lines: [[1, 1]] }] };
  agent("add-items", extra);
  await page.locator('[data-item="more"].current').waitFor();
  await page.evaluate(() => {
    window.told = 0;
    new MutationObserver((changes) => {
      for (const { addedNodes } of changes)
        for (const node of addedNodes)
          if (node.textContent.includes("The list changed.")) window.told++;
    }).observe(document.querySelector(".messages"), { childList: true });
  });
  list("set", other);
  await page.locator('[data-item="else"].current').waitFor();
  list("set", { ...other, items: [{ ...other.items[0], lines: [[2, 2]] }], quiet: true });
  await lost.waitFor();
  assert.equal(await page.evaluate(() => window.told), 1);
  agent("add-items", extra);
  await page.locator('[data-item="more"].current').waitFor();
  await lost.waitFor({ state: "detached" });
  list("set", { ...input, quiet: true });
  await explanations(page, list, input);
  await open();
  await row(page, "300").waitFor();
  // Back leads to the launcher, and a reload stays there. What is open behind
  // it does not take its place in the history.
  const launcher = page.locator(".launcher");
  const start = new URL("/", url).href;
  await page.goBack();
  await launcher.waitFor();
  await page.reload();
  await launcher.waitFor();
  assert.equal(page.url(), start);
  await page.goForward();
  await row(page, "300").waitFor();
  await page.goBack();
  await launcher.waitFor();
  await page.keyboard.press("Escape");
  await launcher.waitFor({ state: "detached" });
  await page.keyboard.press("d");
  await page.waitForURL((next) => next.href !== start);
  await page.goBack();
  await launcher.waitFor();
  assert.equal(page.url(), start);
  await page.goForward();
  await launcher.waitFor({ state: "detached" });
  // This view loads a comparison in two steps, and a second key waits for both.
  const against = page.locator('.selector[aria-label="Compare with"]');
  await against.getByText("HEAD").waitFor();
  const loads = await heldLoads(page);
  let sent = 0;
  const twice = page.waitForRequest(
    (r) => loads.loads(r) && r.url().endsWith("explore") && ++sent === 2,
  );
  await loads.during("d", "d");
  await twice;
  await comparison(page).getByText("HEAD").waitFor();
  // A list can name the comparison that `d` is about to take away.
  // The daemon has to hear of the last step first, or the show loses to it.
  const told = page.waitForRequest(
    (r) => r.url().endsWith("/owner/viewer_state") && r.postDataJSON().context.target?.line === 2,
  );
  await page.keyboard.press("ArrowDown");
  await (await told).response();
  assert.equal(agent("context", { repo }).compare, "HEAD");
  const places = [1, 2].map((n) => ({ path, lines: [n, n], quote: `stable ${n}` }));
  await loads.during(
    "d",
    loads.asks(() => agent("show", { repo, compare: "HEAD", title: "Both", locations: places })),
  );
  await page.locator(".agentPlace").first().waitFor();
  await loads.quiet();
  assert.equal((await against.textContent()).trim(), "HEAD");
  await loads.end();
  await page.getByRole("button", { name: "Close locations" }).click();
  assert.equal(await page.locator(".items .rangeRow").count(), 3);
  await page.locator('[data-item="constructor"]').getByRole("checkbox").click();
  await page.locator('[data-item="constructor"].read').waitFor();
  await page.locator('[data-item="__proto__"]').getByText("0/3").click();
  await box(page, "1").last().click();
  await count(page, "1/3");
  await saved(() => ticked(list("get", { repo }).items), 4);
  await open();
  await at(page, "Range 2 of 3");
  await page.locator('[data-item="__proto__"].current').waitFor();
  // A file saved on disk reloads the view. The reader stays at the range.
  await row(page, "300").getByRole("button").click();
  await at(page, "Range 3 of 3");
  const before = page.url();
  writeFileSync(join(repo, "saved.txt"), "Saved");
  await page.waitForURL((next) => next.href !== before);
  await at(page, "Range 3 of 3");
  await marked("300");
  await page.keyboard.press("Shift+X");
  await count(page, "2/3");
  assert.equal(await box(page, "300").isChecked(), true);
  // Once the file is too short for it, the key ticks no other range.
  for (const name of ["1", "300"]) await box(page, name).click();
  await count(page, "0/3");
  writeFileSync(file, text.split("\n").slice(0, 200).join("\n"));
  const short = page.url();
  await page.getByRole("button", { name: "Reload", exact: true }).click({ timeout: 12000 });
  await page.waitForURL((next) => next.href !== short);
  await page.locator("footer").getByText("head line").waitFor();
  await page
    .locator(".banner")
    .filter({ hasText: /^1 range no longer in the file$/ })
    .waitFor();
  await page.keyboard.press("Shift+X");
  await count(page, "0/3");
  writeFileSync(file, text);
  unlinkSync(join(repo, "saved.txt"));
  list("set", { ...input, items: [] });
  await open();
  await lastChoice(page, env, rvw, repo, path);
  await entryOfAnotherVersion(page, agent, repo, path, pointed);
}
