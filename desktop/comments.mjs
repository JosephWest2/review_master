import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { change } from "./installation.mjs";
import { point as pointAtName } from "./navigation.mjs";
import { routesApply } from "./responses.mjs";
import { selectionFiles } from "./selections.mjs";

// Runs in the packaged application's disposable installation, in CI on
// both platforms. The reader uses paired access. The author uses the CLI.
export function fixture(root, env, rvw) {
  const repo = join(root, "thread-test");
  mkdirSync(repo);
  const cwd = { cwd: repo, env, encoding: "utf8" };
  const git = (...args) =>
    execFileSync(
      "git",
      [
        "-c",
        "user.name=Example",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "core.autocrlf=false",
        ...args,
      ],
      cwd,
    );
  git("init", "-q", "-b", "main");
  const path = "labels 🍐.txt";
  const common = "\t🍐 e\u0301 日本語 result\r\n";
  const removed = `old ${"column ".repeat(55)}end`;
  function commit(side, line) {
    writeFileSync(
      join(repo, path),
      common +
        "second line\r\n" +
        line +
        "\n" +
        Array.from({ length: 5000 }, (_, i) => `label ${i}\n`).join(""),
    );
    const files = selectionFiles(side);
    if (side === "head")
      files["selection-peek.js"] = [
        "function twice(x) { return x * 2; }",
        "",
        "const result = twice(20);",
      ];
    for (const [name, lines] of Object.entries(files)) {
      writeFileSync(join(repo, name), `${lines.join("\n")}\n`);
    }
    git("add", "--", path, ...Object.keys(files));
    git("commit", "-qm", "Update labels");
    return Object.keys(files);
  }
  commit("base", removed);
  const paths = commit("head", "new value");
  const agent = (op, body, session = "author") =>
    JSON.parse(
      execFileSync(rvw, [...op.split(" "), "--json", "--input", "-"], {
        ...cwd,
        env: { ...env, RVW_SESSION: session },
        input: JSON.stringify(body),
      }),
    );
  // A push wait on a session returns at once when one of its reviews was withdrawn,
  // and then counts as listening for a while. So no two fixtures share one.
  const session = basename(root);
  const review = agent(
    "submit",
    {
      repo,
      head: "HEAD",
      base: "HEAD~1",
      title: "Read labels",
      summary: "Check the new label.",
      mode: "non_blocking",
      items: [path, ...paths].map((path) => ({ path })),
    },
    session,
  );
  const wait = { ...cwd, env: { ...env, RVW_SESSION: "listener" } };
  const listens = (page, ...watches) => listeningLine(page, rvw, wait, ...watches);
  return { agent, review, session, path, common, removed, listens };
}

export async function desktopComment(page) {
  const line = page.locator(".source").filter({ hasText: "label 2" }).first();
  const field = page.locator(".blurb textarea");
  const marker = page.locator(".code .marker.comment");
  const open = async () => {
    await line.hover();
    await page.keyboard.press("c");
    await field.waitFor();
  };
  const close = async () => {
    await field.press("Escape");
    await field.waitFor({ state: "detached" });
  };
  await line.dblclick({ position: { x: 8, y: 8 } });
  await open();
  const title = page.locator(".blurbTitle b");
  const selection = await title.textContent();
  assert.match(selection, /1–5$/);
  await field.fill("From the desktop");
  await close();
  await page.keyboard.press("Escape"); // Clear the selection.

  await open();
  assert.equal(await field.inputValue(), "From the desktop");
  assert.equal(await title.textContent(), selection);
  await field.press(process.platform === "darwin" ? "Meta+Enter" : "Control+Enter");
  await marker.waitFor();
  await open();
  assert.equal(await field.inputValue(), "");
  await close();

  await marker.click();
  await field.fill("A reply in progress");
  await close();
  await open();
  assert.equal(await field.inputValue(), "A reply in progress");
  assert.equal(await field.getAttribute("aria-label"), "Reply");
  await field.fill("");
  await close();
  await marker.click();
  assert.equal(await field.inputValue(), "");
  await close();
}

// A command that opens another page while someone writes only offers it.
export async function openWhileTyping(
  page,
  cli,
  { agent, path, review },
  repo,
  folder,
  reportPaint,
) {
  const field = page.locator(".blurb textarea");
  const here = page.url();
  await page.locator(".source").filter({ hasText: "label 2" }).first().hover();
  await page.keyboard.press("c");
  await field.waitFor();
  const another = page.locator(".messages .bar").filter({ hasText: /Another page|wants to show/ });
  const dismiss = async () => {
    await another.getByLabel("Dismiss").click();
    await another.waitFor({ state: "detached" });
  };
  // Also with nothing written yet.
  assert.match(cli("open"), /typing/);
  await dismiss();
  // A project is named.
  cli(folder);
  const project = page.locator(".messages .bar").filter({ hasText: `open · ${basename(folder)}` });
  await project.getByLabel("Dismiss").click();
  await page.keyboard.type("Half a ");
  assert.equal(await field.inputValue(), "Half a ");
  // What agents show in this window waits as well, and each hears of its own.
  const { review_id: current } = review;
  const show = (session, what) => agent("show", { review_id: current, ...what }, session).offered;
  const missed = (session) => agent("context", { review_id: current }, session).not_shown;
  const waiting = (session) =>
    page.locator(".messages .bar").filter({ hasText: `${session} wants to show` });
  const places = [44, 64].map((n) => ({ path, lines: [n, n] }));
  assert.equal(show("guide", { locations: places.slice(1) }), true);
  await waiting("guide")
    .filter({ hasText: `${path}:64` })
    .waitFor();
  assert.equal(show("other", { files: { include: "js$" } }), true);
  await waiting("other").waitFor();
  // The last one of an agent takes the place of the one before.
  assert.equal(show("guide", { title: "Two labels", locations: places }), true);
  await waiting("guide").filter({ hasText: "Two labels" }).waitFor();
  assert.equal(await waiting("guide").count(), 1);
  const told = page.waitForResponse(
    (r) =>
      r.url().endsWith("/owner/viewer_state") &&
      r.ok() &&
      r
        .request()
        .postDataJSON()
        .context.not_shown.some((s) => !s.show.offered),
  );
  await waiting("other").getByLabel("Dismiss").click();
  await told;
  assert.deepEqual([missed("other").agent, missed("other").offered], ["other", undefined]);
  assert.deepEqual([missed("guide").title, missed("guide").offered], ["Two labels", true]);
  assert.equal(missed("third"), undefined);
  await page.keyboard.type("long ");
  assert.equal(await field.inputValue(), "Half a long ");
  await waiting("guide").getByRole("button", { name: "Show", exact: true }).click();
  const list = page.locator(".locations").filter({ hasText: "Two labels" });
  await list.waitFor();
  assert.equal(await field.count(), 0);
  await page.keyboard.press("Escape");
  await list.waitFor({ state: "detached" });
  await page.locator(".source").filter({ hasText: "label 2" }).first().hover();
  await page.keyboard.press("c");
  await field.waitFor();
  assert.equal(await field.inputValue(), "Half a long ");
  // The offer of a review leaves its own notice alone, and goes when the review does.
  const { review_id } = agent("submit", {
    repo,
    head: "HEAD",
    title: "Soon withdrawn",
    items: [{ path }],
    mode: "blocking",
  });
  const about = page.locator(".messages .bar").filter({ hasText: "Soon withdrawn" });
  await about.filter({ hasText: "Blocking review" }).waitFor();
  assert.match(cli("open", review_id), /typing/);
  await about.filter({ hasText: "Ready to open" }).waitFor();
  assert.equal(await about.filter({ hasText: "Blocking review" }).count(), 1);
  agent("withdraw", { review_id });
  await about.filter({ hasText: "Ready to open" }).waitFor({ state: "detached" });
  // An agent hears it too.
  const { opening, offered, view } = agent("context", { repo: folder });
  assert.deepEqual([opening, offered], [true, true]);
  // The notice says which agent, and what.
  await another.filter({ hasText: `wants to show ${basename(folder)}` }).waitFor();
  // Until the page is open, each answer says so.
  const again = agent("context", { repo: folder, view });
  assert.deepEqual([again.opening, again.offered], [false, true]);
  // Once the notice is gone, so is the page, and the agent hears it. The daemon notices the
  // end of a request.
  const gone = async (view) => {
    for (const end = Date.now() + 5000; ; await new Promise((done) => setTimeout(done, 50))) {
      try {
        const { offered } = agent("context", { repo: folder, view });
        assert.ok(Date.now() < end, `still there, offered: ${offered}`);
      } catch (error) {
        if (!/no longer showing/.test(error.stdout)) throw error;
        return;
      }
    }
  };
  await dismiss();
  await gone(view);
  // A link in a paired browser takes the place of the notice.
  const offers = () => {
    const { offered, view } = agent("context", { repo: folder });
    assert.equal(offered, true);
    return view;
  };
  const replaced = offers();
  await page.evaluate(async () => {
    const { owner } = await import("/session.js");
    await owner("open_link", { path: "/r/rv_fff0" });
  });
  await gone(replaced);
  assert.match(cli("open"), /typing/);
  assert.equal(page.url(), here);
  await page.keyboard.type("text");
  assert.equal(await field.inputValue(), "Half a long text");
  const offer = page.locator(".messages .bar").filter({ hasText: "Ready to open" });
  await offer.getByRole("button", { name: "Open", exact: true }).click();
  await page.locator(".launcher .queue h2").waitFor();
  await page.goBack();
  await page.locator(".code .marker.draft").first().click();
  assert.equal(await field.inputValue(), "Half a long text");
  await field.fill("");
  // Nobody has to say that the page with the notice went away. The pages after it take keys
  // once they are painted.
  const paint = await page.addInitScript(reportPaint);
  for (const leave of ["goBack", "reload"]) {
    const left = offers();
    await another.waitFor();
    await field.press("Escape");
    await field.waitFor({ state: "detached" });
    await page[leave]();
    await gone(left);
    if (leave === "goBack") await page.goForward();
    await page.locator(".source[data-presented], .source [data-presented]").first().waitFor();
    await page.locator(".source").filter({ hasText: "label 2" }).first().hover();
    await page.keyboard.press("c");
    await field.waitFor();
  }
  await paint.dispose();
  // Opened, it is a page like any other.
  const last = offers();
  await another.getByRole("button", { name: "Open", exact: true }).click();
  await page.locator(".source").filter({ hasText: "Plain directory" }).first().waitFor();
  const open = agent("context", { repo: folder, view: last });
  assert.deepEqual([open.opening, open.offered], [false, undefined]);
  await page.goBack();
  await page.locator(".source").filter({ hasText: "label 2" }).first().waitFor();
}

// An open push editor says when an agent starts to wait. It goes on saying so between the
// waits of an agent, until it is closed.
export async function listeningLine(page, rvw, options, deaf, ...watches) {
  const box = page.locator(".blurb");
  const yes = box.getByText("Push · an agent has been waiting", { exact: true });
  const no = box.getByText("Push · for the next agent", { exact: true });
  await no.waitFor();
  const size = await box.boundingBox();
  const start = (watch) =>
    spawn(rvw, ["wait", "--until", "push", ...watch], { ...options, stdio: "ignore" });
  // The window hears of waits on something else and still says no.
  const hears = (count) =>
    page.waitForResponse(
      async (r) => r.url().endsWith("/owner/events") && (await r.json()).listening.length === count,
    );
  const painted = () => page.evaluate(() => new Promise(requestAnimationFrame));
  const told = hears(deaf.length);
  const others = deaf.map(start);
  try {
    await told;
    await painted();
    assert.ok(await no.isVisible());
  } finally {
    for (const other of others) other.kill();
  }
  for (const watch of watches) {
    const wait = start(watch);
    let ended;
    try {
      await yes.waitFor();
      assert.equal(await no.isVisible(), false);
      assert.deepEqual(await box.boundingBox(), size);
      ended = hears(0);
    } finally {
      wait.kill();
    }
    await ended;
    await painted();
    assert.ok(await yes.isVisible());
    await page.keyboard.press("Escape");
    await box.waitFor({ state: "detached" });
    await page.keyboard.press("p");
    await no.waitFor();
  }
  await box.getByRole("checkbox", { name: "Push" }).uncheck();
  assert.equal((await no.count()) + (await yes.count()), 0);
  await box.getByRole("checkbox", { name: "Push" }).check();
}

export async function browserComments(
  page,
  { agent, review, session, path, common, removed, listens },
) {
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(review.items[0].url);
  const author = () => agent("status", { review_id: review.review_id }).threads;
  const code = page.locator(".code");
  const source = (text) => code.locator(".source").filter({ hasText: text }).first();
  const field = page.locator(".blurb textarea");
  const press = (key) => page.keyboard.press(key);
  async function post(body) {
    await field.fill(body);
    await field.press("Control+Enter");
    await field.waitFor({ state: "detached" });
  }
  const check = (body, side, lines, quote, columns = null) => {
    const t = author().find((t) => t.comments[0].body === body);
    assert.ok(t, body);
    assert.equal("intent" in t, false);
    assert.deepEqual(t.original.data, { path, side, lines, columns });
    assert.equal(t.original.quote, quote);
    return t.id;
  };
  await source("new value").hover();
  const push = page.getByRole("checkbox", { name: "Push" });
  await press("p");
  assert.equal(await push.isChecked(), true);
  await field.press("Escape");
  await press("c");
  assert.equal(await push.isChecked(), false);
  await field.fill("Line one");
  await field.press("Enter");
  await page.keyboard.type("Line two");
  await push.check();
  await press("Escape");
  const draft = code.locator(".draft");
  await draft.hover();
  await page.getByText(/Draft push · Line one/).waitFor();
  await draft.click();
  assert.equal(await push.isChecked(), true);
  const height = () => field.evaluate((n) => n.offsetHeight / innerHeight);
  const low = await height();
  await field.fill("Long\n".repeat(80));
  const high = await height();
  assert.ok(low < 0.2 && high > 0.3 && high < 0.4, `${low} to ${high} of the window`);
  await field.fill("Line one\nLine two");
  await push.uncheck();
  assert.equal(await field.inputValue(), "Line one\nLine two");
  await field.press("Control+Enter");
  await field.waitFor({ state: "detached" });
  check("Line one\nLine two", "head", [3, 3], "new value");
  // Drag using real rendered glyph boundaries. Includes a tab, astral
  // scalar, combining mark, wide characters and the intervening CRLF.
  const boundary = (line, offset) =>
    line.evaluate((node, offset) => {
      const range = document.createRange();
      range.setStart((node.querySelector(".ink") ?? node).firstChild, offset);
      range.collapse(true);
      const box = range.getBoundingClientRect();
      return [box.left + 0.5, box.top + box.height / 2];
    }, offset);
  await page.mouse.move(...(await boundary(source("result"), 1)));
  await page.mouse.down();
  await page.mouse.move(...(await boundary(source("second line"), 6)), { steps: 6 });
  await page.mouse.up();
  await press("p");
  await field.fill("Selection");
  await field.press("Escape");
  await press("Escape"); // Clear the selection before resuming its draft from the line.
  await source("result").hover();
  await press("c");
  assert.equal(await field.inputValue(), "Selection");
  assert.equal(await push.isChecked(), true);
  await push.uncheck();
  await field.press("Control+Enter");
  await field.waitFor({ state: "detached" });
  check("Selection", "head", [1, 2], `${common.slice(1)}second`, [2, 6]);

  await press("s");
  await page.locator(".split .base .source").first().waitFor();
  await press("y");
  await page.locator(".split.wrap .base .source").first().waitFor();
  const left = source("old column");
  await left.hover({ position: { x: 45, y: 35 } });
  await press("c");
  await post("Removed");
  const thread_id = check("Removed", "base", [3, 3], removed);
  const marker = code.locator(".base .marker");
  async function preserveReply(line, body, label = "Reply") {
    await field.fill(body);
    await field.press("Escape");
    await line.hover();
    await press("p");
    assert.equal(await push.isChecked(), true);
    assert.equal(await field.inputValue(), "");
    await field.press("Escape");
    await line.hover();
    await press("c");
    assert.equal(await field.getAttribute("aria-label"), label);
    assert.equal(await field.inputValue(), body);
  }
  await marker.click();
  await preserveReply(left, "Still typing");
  await page.keyboard.press("ArrowLeft");
  const row = await left.boundingBox();
  const point = [row.x + row.width - 15, row.y + 35];
  await page.mouse.move(...point);
  const under = () =>
    page.evaluate(([x, y]) => document.elementFromPoint(x, y)?.closest(".row")?.id, point);
  const id = await under();
  assert.ok(id);
  agent("reply", { thread_id, claim: true, body: "Live reply" });
  await page.locator(".reply summary").filter({ hasText: "Live reply" }).waitFor();
  const state = page.locator(".threadState");
  const claim = state.filter({ hasText: "Taken by author" });
  await claim.waitFor();
  agent("reply", { thread_id, release: true });
  await claim.waitFor({ state: "detached" });
  agent("reply", { thread_id, state: "resolved" });
  await state.getByText("Resolved", { exact: true }).waitFor();
  await state.getByText("by agent author", { exact: true }).waitFor();
  assert.equal(await under(), id);
  assert.deepEqual(await left.boundingBox(), row);
  assert.equal(await field.evaluate((n) => document.activeElement === n), true);
  await page.keyboard.type("!");
  assert.equal(await field.inputValue(), "Still typin!g");
  await page.getByRole("button", { name: "Reopen", exact: true }).click();
  await state.getByText("Sent", { exact: true }).waitFor();
  assert.doesNotMatch(await state.textContent(), /by agent/);
  // The button is gone. The next letters belong to the reply, not to shortcuts.
  const typesOn = async () => {
    const before = await field.inputValue();
    await page.keyboard.type("rq");
    assert.equal(await field.inputValue(), before.replace(/g$/, "rqg"));
    await press("Backspace");
    await press("Backspace");
  };
  await typesOn();
  await page.locator(".threadLog").click();
  await typesOn();
  await page.evaluate(() => document.activeElement.blur());
  await typesOn();
  await field.press("Escape");
  agent("reply", { thread_id, state: "declined", body: "No change needed" });
  await code.locator(".marker.unread").waitFor();
  await marker.click();
  await page.getByText("Declined", { exact: true }).waitFor();
  await state.getByText("by agent author", { exact: true }).waitFor();
  await page.getByRole("button", { name: "Resolve", exact: true }).click();
  await state.getByText("Resolved", { exact: true }).waitFor();
  assert.doesNotMatch(await state.textContent(), /by agent/);
  // An agent takes away the button that has the focus.
  await page.getByRole("button", { name: "Reopen", exact: true }).focus();
  agent("reply", { thread_id, state: "open" });
  await page.locator(".threadState strong").filter({ hasText: "Answered" }).waitFor();
  assert.equal(await field.evaluate((n) => document.activeElement === n), true);
  await state.getByText("by agent author", { exact: true }).waitFor();
  assert.equal(await field.inputValue(), "Still typin!g");
  await field.press("Control+Enter");
  await field.waitFor({ state: "detached" });
  assert.equal(
    author()
      .find((t) => t.id === thread_id)
      .comments.at(-1).body,
    "Still typin!g",
  );
  await source("label 3").hover();
  await code.evaluate((n) => {
    n.scrollTop += 60;
  });
  await page.waitForFunction(
    () => document.querySelector(".active .source")?.textContent === "label 6",
  );
  await press("c");
  await post("After scroll");
  check("After scroll", "base", [10, 10], "label 6");

  await press("?");
  await page.getByRole("dialog", { name: "Commands and keys" }).waitFor();
  await page.getByText("Comment on target", { exact: false }).first().waitFor();
  await press("Escape");
  await press("Control+g");
  await page.getByLabel("Line number", { exact: true }).fill("75");
  await press("Enter");
  await code.locator(".active").filter({ hasText: "label 71" }).waitFor();
  await press("ArrowDown");
  await press("Shift+ArrowDown");
  await press("p");
  assert.equal(await push.isChecked(), true);
  await push.uncheck();
  assert.equal(await page.getByRole("button", { name: /^Post/ }).isDisabled(), true);
  await field.press("Escape");
  await press("Control+Shift+p");
  await page.getByLabel("Find a command").fill("Comment on target");
  await press("Enter");
  await post("By keyboard");
  check("By keyboard", "head", [76, 77], "label 72\nlabel 73");
  const overview = page.locator(".threadMarks .marker[aria-label*='Selection']");
  await overview.click();
  await page.locator(".reply").filter({ hasText: "Selection" }).waitFor();
  await code.locator(".active").filter({ hasText: "result" }).waitFor();
  await page.getByRole("button", { name: "Resolve", exact: true }).click();
  await page.locator(".threadState strong").filter({ hasText: "Resolved" }).waitFor();
  await press("Escape");
  const resolved = code.locator(".marker.resolved");
  await resolved.waitFor();
  // Resolving a thread must leave its marker inside the original row's gutter.
  assert.ok(
    await resolved.evaluate((el) => {
      const mark = el.getBoundingClientRect();
      const source = el.parentElement.querySelector(".source").getBoundingClientRect();
      return mark.right < source.left && mark.top >= source.top && mark.bottom <= source.bottom;
    }),
  );

  // The margin around the sign opens it too, over the full height of the row. A press
  // that leaves it marks lines, and one on the number beside it only goes to the line.
  const [x, y, below, digit] = await resolved.evaluate((el) => {
    const cell = el.parentElement;
    const { left, bottom } = cell.getBoundingClientRect();
    const next = cell.closest(".row").nextElementSibling.getBoundingClientRect();
    const number = cell.querySelector(".number").getBoundingClientRect();
    const padding = parseFloat(getComputedStyle(cell.querySelector(".number")).paddingRight);
    return [left + 22, bottom - 2, next.top + 5, number.right - padding - 2];
  });
  await page.mouse.click(x, y);
  await page.locator(".reply").filter({ hasText: "Selection" }).waitFor();
  await press("Escape");
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x, below, { steps: 3 });
  await page.mouse.up();
  await press("c");
  await page
    .locator(".blurbTitle")
    .getByText(/ · \d+–\d+$/)
    .first()
    .waitFor();
  await press("Escape");
  await press("Escape");
  await page.mouse.click(digit, y);
  assert.equal(await page.locator(".blurb").count(), 0);

  // Pause the location lookup and the subsequent page load independently.
  // Neither gap can turn the previous active row into a comment target.
  const route = "**/owner/file_rows";
  const lookup = Promise.withResolvers(),
    pageLoad = Promise.withResolvers();
  const releaseLookup = Promise.withResolvers(),
    releasePage = Promise.withResolvers();
  await page.route(route, async (r) => {
    const args = r.request().postDataJSON();
    if (args.base_lines?.[0]?.[0] === 4000) {
      lookup.resolve();
      await releaseLookup.promise;
    } else if (args.offset > 3500) {
      pageLoad.resolve();
      await releasePage.promise;
    }
    await r.continue();
  });
  const until = async (promise) => {
    let timer;
    try {
      await Promise.race([
        promise,
        new Promise((_, reject) => {
          timer = setTimeout(() => reject(Error("Expected a file_rows request")), 5000);
        }),
      ]);
    } finally {
      clearTimeout(timer);
    }
  };
  try {
    await press("Control+g");
    await page.getByLabel("Line side").selectOption("base");
    await page.getByLabel("Line number").fill("4000");
    await press("Enter");
    await until(lookup.promise);
    await press("c");
    assert.equal(await field.count(), 0);
    releaseLookup.resolve();
    await until(pageLoad.promise);
    await press("c");
    assert.equal(await field.count(), 0);
    releasePage.resolve();
    await code.locator(".active").filter({ hasText: "label 3996" }).waitFor();
    await press("c");
    await post("After paging");
    check("After paging", "base", [4000, 4000], "label 3996");
  } finally {
    releaseLookup.resolve();
    releasePage.resolve();
    await page.unroute(route);
  }
  const feedback = page.getByRole("button", { name: /^Feedback/ });
  await feedback.click();
  await page.getByLabel("Hold until I publish").click();
  await feedback.filter({ hasText: "Holding" }).waitFor();
  await page.getByText("Comment on file", { exact: true }).click();
  await post("Whole file");
  await feedback.click();
  await page.getByText("Comment on review", { exact: true }).click();
  await post("Whole review");
  assert.ok(!author().some((t) => t.comments[0].body.startsWith("Whole")));
  await feedback.filter({ hasText: "2 held" }).waitFor();
  await code.focus();
  await press("ArrowDown");
  await press("Shift+ArrowDown");
  await press("p");
  await push.uncheck();
  await page.getByRole("button", { name: "Hold", exact: true }).waitFor();
  await push.check();
  // An older daemon behind an open window does not say who listens.
  const polls = "**/owner/events";
  let answered = false;
  const next = page.waitForRequest((r) => answered && r.url().endsWith("/owner/events"));
  const answer = async (route) => {
    const response = await route.fetch();
    const { listening, ...json } = await response.json();
    answered = true;
    await route.fulfill({ response, json });
  };
  await page.route(polls, answer, { times: 1 });
  assert.deepEqual((await next).postDataJSON().listening, []);
  const other = agent("submit", { repo: ".", head: "HEAD", mode: "non_blocking" });
  const deaf = [[other.review_id], ["--watch-session", "nobody"], ["--repo", "."]];
  await listens(page, deaf, [review.review_id], ["--watch-session", session]);
  agent("withdraw", { review_id: other.review_id });
  await field.press("Control+Enter");
  await page.getByText("You · Push").waitFor();
  const { events: pushes } = agent("wait", { reviews: [review.review_id], until: "push" });
  assert.equal(pushes.length, 1);
  const pushed = pushes[0].thread;
  assert.equal(pushed.comments[0].body, "");
  assert.equal(pushed.comments[0].push, true);
  assert.equal(pushed.original.quote, "label 3997\nlabel 3998");
  agent("reply", { thread_id: pushed.id, claim: true, body: "Beside the selection" });
  await page.locator(".reply .markdown").filter({ hasText: "Beside the selection" }).waitFor();
  await press("Escape");
  await feedback.filter({ hasText: "2 held" }).waitFor();
  await code.focus();
  await press("r");
  await page
    .getByText("Agents can read your 2 held comments once this response is recorded.")
    .waitFor();
  const described = await page
    .getByRole("button", { name: "Record response" })
    .evaluate((el) => document.getElementById(el.getAttribute("aria-describedby"))?.textContent);
  assert.match(described, /your 2 held comments once/);
  await press("Escape");
  assert.ok(!author().some((t) => t.comments[0].body.startsWith("Whole")));
  await feedback.click();
  await page.getByRole("button", { name: "Publish held comments (2)" }).click();
  await feedback.filter({ hasNotText: "held" }).waitFor();
  const events = agent("wait", { reviews: [review.review_id] }).events.filter(
    (e) => e.type === "thread.created",
  );
  assert.equal(events.at(-2).thread.anchor.data.path, path);
  assert.equal(events.at(-2).thread.anchor.data.lines, null);
  assert.equal(events.at(-1).thread.anchor.data, null);
  assert.equal(events.at(-1).thread.comments[0].body, "Whole review");
  assert.ok(events.every((e) => !("intent" in e.thread)));

  await code.focus();
  // The first one closes the thread, and what is marked counts until the second.
  await press("Escape");
  await press("Escape");
  const held = source("label 3999");
  await held.hover();
  await press("c");
  await field.fill("Held line");
  await field.press("Escape");
  await held.hover();
  await press("p");
  assert.equal(await field.inputValue(), "Held line");
  assert.equal(await push.isChecked(), false);
  await field.press("Control+Enter");
  await field.waitFor({ state: "detached" });
  await feedback.filter({ hasText: "1 held" }).waitFor();
  await code.locator(".marker.held").click();
  // What is written there changes the held comment.
  await preserveReply(held, "Private change", "Held comment");
  await field.fill("");
  await field.press("Escape");
  assert.ok(!author().some((t) => t.comments[0].body === "Held line"));
  await feedback.click();
  await page.getByRole("button", { name: "Publish held comments (1)" }).click();
  await feedback.filter({ hasNotText: "held" }).waitFor();
  check("Held line", "base", [4003, 4003], "label 3999");
  // Restore the saved wrap preference before exploring the repository.
  if (await code.evaluate((el) => el.classList.contains("wrap"))) {
    await code.focus();
    await press("y");
    await page.locator(".code:not(.wrap) .row").first().waitFor();
  }
  // Neither key should target the call beside the second pane.
  const open = page.waitForResponse(
    (r) =>
      r.url().endsWith("/owner/viewer_state") &&
      r.request().postDataJSON().context.target?.text.startsWith("function twice"),
  );
  await page.goto(review.items.at(-1).url);
  await open;
  // What an agent says about a place goes when the reader follows a name from it.
  const place = { path: "selection-peek.js", lines: [3, 3], quote: "const result" };
  const { review_id } = review;
  agent("show", { review_id, locations: [{ ...place, reason: "Look here" }] });
  await page.locator(".agentBanner").waitFor();
  await pointAtName(page, "twice(20)", "twice");
  await press("g");
  await page.locator(".agentBanner").waitFor({ state: "detached" });
  await pointAtName(page, "twice(20)", "twice");
  await press("v");
  const twice = page
    .locator(".secondPane .source")
    .filter({ hasText: "function twice" })
    .getByText("twice", { exact: true });
  // Ending at the start of a line leaves that line out.
  const call = page.locator(".secondPane .source").nth(2).locator(".ink > *").first();
  await page.mouse.move(...(await boundary(twice, 0)));
  await page.mouse.down();
  await page.mouse.move(...(await boundary(call, 0)), { steps: 5 });
  await page.mouse.up();
  await press("c");
  assert.match(
    await page.locator(".blurbTitle b").textContent(),
    /selection-peek\.js · head lines 1–2 · 10–/,
  );
  await field.press("Escape");
  for (const key of ["c", "p"]) {
    await page.mouse.move(...(await boundary(twice, 0)));
    await page.mouse.down();
    await page.mouse.move(...(await boundary(twice, 5)), { steps: 5 });
    await page.mouse.up();
    assert.equal(
      await page.evaluate(() => [...CSS.highlights.get("second-selection")].join("")),
      "twice",
    );
    await press(key);
    assert.equal(
      await page.locator(".blurbTitle b").textContent(),
      "selection-peek.js · head line 1 · 10–14",
    );
    assert.equal(await push.isChecked(), key === "p");
    if (key === "c") await field.press("Escape");
  }
  await field.press("Control+Enter");
  await page.getByText("You · Push").waitFor();
  const sent = agent("wait", { reviews: [review.review_id], until: "push" }).events.at(-1).thread;
  assert.deepEqual(sent.original.data, {
    path: "selection-peek.js",
    side: "head",
    lines: [1, 1],
    columns: [10, 14],
  });
  assert.equal(sent.original.quote, "twice");
  await press("Escape");
  await twice.dblclick();
  await source("twice(20)").dblclick({ position: { x: 8, y: 8 } });
  await press("p");
  assert.match(await page.locator(".blurbTitle b").textContent(), /head line 3 · 1–5$/);
  await field.press("Escape");
  assert.deepEqual(errors, []);
}

// Each case replaces the renderer before zoom uncovers a stationary mouse.
// Compare the author's stored anchor with the painted cell, not the active row.
export async function zoomComments(page, { agent, review, path }, zoom, resize) {
  const press = (key) => page.keyboard.press(key);
  const labels = page.locator('.code[aria-label^="labels"]');
  const open = async () => {
    // A reload of the same URL would restore the previous history entry.
    await page.goto(review.items[1].url);
    await page.locator('.code[aria-label="selection-changes.txt"] .row').first().waitFor();
    await page.goto(review.items[0].url);
    await labels.locator(".row").first().waitFor();
    await page.mouse.move(140, 300);
  };
  async function uncover(x, y, side, file, body) {
    await zoom("=", 1.5);
    const point = [x / 1.2, y / 1.2];
    await page.waitForFunction(
      ([x, y]) => document.elementFromPoint(x, y)?.closest(".cell"),
      point,
    );
    return postUnderPointer(point, side, file, body);
  }
  async function postUnderPointer(point, side, file, body) {
    const { line, quote } = await page.evaluate(
      ([x, y, side]) => {
        const cell = document.elementFromPoint(x, y).closest(".cell");
        if (cell.dataset.side !== side) throw Error("Unexpected side under mouse");
        return {
          line: Number([...cell.querySelectorAll(".number")].at(-1).textContent),
          quote: cell.querySelector(".source").textContent,
        };
      },
      [...point, side],
    );
    assert.ok(line > 1);
    await press("c");
    const field = page.locator(".blurb textarea");
    await field.fill(body);
    await field.press("Control+Enter");
    await field.waitFor({ state: "detached" });
    const { threads } = agent("status", { review_id: review.review_id });
    const { original } = threads.find((t) => t.comments[0].body === body);
    assert.deepEqual(original.data, { path: file, side, lines: [line, line], columns: null }, body);
    assert.equal(original.quote, quote);
    return line;
  }
  for (const split of [true, false]) {
    await open();
    await press("s");
    await page.locator(".code.split .row").first().waitFor();
    if (!split) {
      await press("s");
      await page.locator(".code:not(.split) .row").first().waitFor();
    }
    // The keys leave the change that the file opened at.
    await page.mouse.move(700, 342);
    // In the middle of a line at both sizes, as the edges are only certain to a pixel.
    await page.mouse.move(240, 342);
    await uncover(240, 342, split ? "base" : "head", path, split ? "Split" : "Unified");
    await zoom("-", 1.25);
  }
  await open();
  // A deliberate jump must survive the same layout change.
  await press("Home");
  await press("ArrowDown");
  await press("s");
  await labels.locator(".active[data-row='1']").waitFor();
  await page.mouse.move(240, 342);
  await zoom("=", 1.5);
  await press("c");
  await page.locator(".blurb textarea").waitFor();
  assert.match(await page.locator(".blurbTitle b").textContent(), /head line 2\b/);
  await press("Escape");
  await zoom("-", 1.25);
  await open();
  // This hover is only a fallback until Back makes it a destination.
  await labels.locator("#row-15 .source").hover();
  const file = "selection-offset.txt";
  const item = page.locator(".itemLink").filter({ hasText: file });
  const box = await item.boundingBox();
  const x = Math.floor(box.x + box.width / 2);
  const y = Math.floor(box.y + box.height / 2);
  await page.mouse.click(x, y);
  await page.locator(`.code[aria-label="${file}"] .row`).first().waitFor();
  await page.mouse.move(700, 336);
  await page.mouse.move(x, y);
  const line = await uncover(x, y, "head", file, "Sidebar");
  const captureCopy = () =>
    page.evaluate(() => {
      Object.defineProperty(navigator, "clipboard", {
        value: {
          async write([item]) {
            window.copied = await (await item.getType("text/plain")).text();
          },
        },
      });
    });
  await captureCopy();
  await press("Shift+ArrowDown");
  await zoom("-", 1.25);
  await zoom("=", 1.5);
  await press(process.platform === "darwin" ? "Meta+c" : "Control+c");
  await page.waitForFunction(() => window.copied);
  assert.equal(await page.evaluate(() => window.copied), `stable ${line}\nstable ${line + 1}\n`);

  await zoom("-", 1.25);
  await page.goBack();
  await labels.locator("#row-15.active").waitFor();
  await zoom("=", 1.5);
  await press("c");
  await page.locator(".blurb textarea").waitFor();
  assert.match(await page.locator(".blurbTitle b").textContent(), /head line 15\b/);
  await press("Escape");
  // At 125% this destination fits above the bottom edge. At 150% it
  // would drop out of view and expose a different line under the mouse.
  await zoom("-", 1.25);
  await open();
  await page.mouse.move(240, 342);
  await press("Control+g");
  await page.getByLabel("Line number", { exact: true }).fill("23");
  await press("Enter");
  const destination = labels.locator(".active").filter({ hasText: "label 19" });
  await destination.waitFor();
  await zoom("=", 1.5);
  await page.waitForFunction(() => document.elementFromPoint(200, 280)?.closest(".cell"));
  await zoom("-", 1.25);
  await page.waitForFunction(() => document.elementFromPoint(240, 342)?.closest("aside"));
  await press("c");
  const editor = page.locator(".blurb textarea");
  await editor.fill("Keyboard destination after zoom");
  await editor.press("Control+Enter");
  await editor.waitFor({ state: "detached" });
  const { threads } = agent("status", { review_id: review.review_id });
  const saved = threads.find((t) => t.comments[0].body === "Keyboard destination after zoom");
  assert.deepEqual(saved.original.data, { path, side: "head", lines: [23, 23], columns: null });
  assert.equal(saved.original.quote, "label 19");
  await captureCopy();
  await press("Shift+ArrowDown");
  await press(process.platform === "darwin" ? "Meta+c" : "Control+c");
  await page.waitForFunction(() => window.copied);
  assert.equal(await page.evaluate(() => window.copied), "label 19\nlabel 20\n");
  // Once a wheel scroll takes the pinned row out of view, commands
  // should follow the stationary pointer as they did before zooming.
  await zoom("0", 1);
  await open();
  await captureCopy();
  await page.mouse.move(690, 430);
  await press("Home");
  await press("ArrowDown");
  await labels.locator(".active").filter({ hasText: "second line" }).waitFor();
  await zoom("=", 1.1);
  await zoom("-", 1);
  await page.mouse.wheel(0, 120);
  await page.waitForFunction(() => document.querySelector(".code").scrollTop >= 119);
  const hovered = await postUnderPointer([690, 430], "head", path, "Scrolled after zoom");
  await press("Shift+ArrowDown");
  await press(process.platform === "darwin" ? "Meta+c" : "Control+c");
  await page.waitForFunction(() => window.copied);
  assert.equal(
    await page.evaluate(() => window.copied),
    `label ${hovered - 4}\nlabel ${hovered - 3}\n`,
  );
  // A busy renderer can finish the whole zoom round trip before the frame
  // that checks the pointer again. Hold that frame until zoom is back at 100%.
  await open();
  await page.mouse.move(690, 430);
  await press("Home");
  await press("ArrowDown");
  await labels.locator(".active").filter({ hasText: "second line" }).waitFor();
  await zoomBackBeforeNextFrame(page, zoom);
  // The keyboard destination is still in view, so it keeps priority.
  await press("c");
  await page.locator(".blurb textarea").waitFor();
  assert.match(await page.locator(".blurbTitle b").textContent(), /head line 2\b/);
  await press("Escape");
  await page.mouse.wheel(0, 120);
  await page.waitForFunction(() => document.querySelector(".code").scrollTop >= 119);
  await postUnderPointer([690, 430], "head", path, "Scrolled after a quick zoom round trip");
  // Wrapped rows are taller than a line. With the mouse resting on the code
  // while wrap mode opens a new viewer, a resize or a late zoom recheck must
  // leave the same line under it, and so must a zoom after a click.
  await open();
  await page.mouse.move(690, 430);
  await press("y");
  await page.locator(".code.wrap").waitFor();
  const under = (y = 430) =>
    page.evaluate((y) => document.elementFromPoint(690, y).closest(".row").dataset.row, y);
  const frames = () =>
    page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const row = await under();
  const moved = [];
  for (const [name, change] of [
    ["resize", () => resize(1200)],
    ["resize back", () => resize(1280)],
    ["late zoom recheck", () => zoomBackBeforeNextFrame(page, zoom)],
  ]) {
    await change();
    await frames();
    const now = await under();
    if (now !== row) moved.push(`${name}: row ${row} to ${now}`);
  }
  // Zoom after a click, with no mouse move between them. A scroll event can
  // redraw the viewer at the new scale before its rows are laid out again,
  // so send one with the first resize at that scale.
  await open();
  await labels.evaluate((el) => {
    el.scrollTop = 700;
  });
  await frames();
  await frames();
  await page.mouse.move(690, 410);
  await page.mouse.down();
  await page.mouse.up();
  await frames();
  const clicked = await under(410);
  await labels.evaluate((el) => {
    const scale = devicePixelRatio;
    const zoomed = () => {
      if (devicePixelRatio === scale) return;
      removeEventListener("resize", zoomed);
      el.dispatchEvent(new Event("scroll"));
    };
    addEventListener("resize", zoomed);
  });
  await zoom("=", 1.1);
  await zoom("-", 1);
  await frames();
  const now = await under(410);
  if (now !== clicked) moved.push(`zoom after a click: row ${clicked} to ${now}`);
  assert.deepEqual(moved, []);
  await press("y");
  await page.locator(".code:not(.wrap)").waitFor();
}

// Hold the animation frames the page asks for at the zoomed scale, then
// zoom back and release them, so they run after both zoom steps.
async function zoomBackBeforeNextFrame(page, zoom) {
  await page.evaluate(() => {
    const scale = devicePixelRatio;
    const schedule = window.requestAnimationFrame;
    const held = [];
    window.heldFrames = held;
    window.requestAnimationFrame = (callback) => {
      if (devicePixelRatio === scale) return schedule.call(window, callback);
      held.push(callback);
      return 0;
    };
    window.releaseFrames = () => {
      window.requestAnimationFrame = schedule;
      for (const callback of held) schedule.call(window, callback);
      delete window.heldFrames;
      delete window.releaseFrames;
      return new Promise((resolve) => schedule.call(window, resolve));
    };
  });
  try {
    await zoom("=", 1.1);
    // Zoom back only once the viewer has laid out the zoomed page.
    await page.waitForFunction(() => window.heldFrames.length > 0, null, { polling: 20 });
    await zoom("-", 1);
  } finally {
    await page.evaluate(() => window.releaseFrames());
  }
}

// The same list in the installed reader and a paired browser.
// Drafts written on other snapshots than the one on screen.
export async function awayDrafts(page, root, { agent }) {
  const repo = join(root, "away-drafts");
  mkdirSync(repo);
  const git = (...args) => execFileSync("git", args, { cwd: repo, encoding: "utf8" });
  const lines = Array.from({ length: 30 }, (_, i) => `const row${i} = ${i};\n`);
  const commit = (name, text) => {
    writeFileSync(join(repo, name), text);
    git("add", "-A");
    git("-c", "user.name=T", "-c", "user.email=t@example.invalid", "commit", "-qm", "Change");
  };
  git("init", "-qb", "main");
  commit("before.js", lines.join(""));
  git("mv", "before.js", "after.js");
  lines[20] = "const row20 = 'new';\n";
  commit("after.js", lines.join(""));
  const { review_id, url } = agent("submit", {
    repo,
    head: "HEAD",
    base: "HEAD~1",
    mode: "non_blocking",
    items: [{ path: "after.js" }],
  });
  const revise = (text) => {
    commit("after.js", text);
    agent("revise", { review_id, head: "HEAD", base: "main~2", notes: "More" });
  };
  const press = (key) => page.keyboard.press(key);
  const button = (name) => page.getByRole("button", { name, exact: true });
  const field = page.locator(".blurb textarea");
  const row = (text, side = "head") =>
    page.locator(`.code [data-side=${side}] .source`).filter({ hasText: text }).first();
  const opens = async (key, line, side) => {
    await row(line, side).hover();
    await press(key);
    return field.inputValue();
  };
  const write = async (line, text, side) => {
    assert.equal(await opens("c", line, side), "");
    await field.fill(text);
    await press("Escape");
    await field.waitFor({ state: "detached" });
  };
  const revision = (n) => page.getByLabel("Revision", { exact: true }).selectOption(String(n));
  await page.goto(url);
  await button("Split").click();
  await write("row9 =", "Posted");
  await opens("c", "row9 =");
  await field.press("Control+Enter");
  await field.waitFor({ state: "detached" });
  await write("row20 = 20", "Old side", "base");
  await write("row9 =", "Beside a comment");
  await write("row5 =", "From the first\nin two lines");
  // A lookup that fails is tried again. Here the time until then is cut short.
  await page.evaluate(() => {
    const start = window.setTimeout;
    window.setTimeout = (run, ms, ...rest) =>
      ms === 5000 ? window.retries.push(run) : start(run, ms, ...rest);
    window.retries = [];
  });
  lines.push("added(1);\n");
  revise(lines.join(""));
  await page.route("**/owner/place_drafts", (route) => route.fulfill({ status: 500, body: "{}" }));
  await revision(2);
  await page.locator(".feedbackButton").filter({ hasText: "3 outdated drafts" }).waitFor();
  await write("row5 =", "From the second");
  await page.unroute("**/owner/place_drafts");
  await page.waitForFunction(() => window.retries.length);
  await page.evaluate(() => {
    for (const run of window.retries) run();
  });
  await page.locator(".feedbackButton").filter({ hasNotText: "outdated" }).waitFor();
  // Answering says how many are not sent, and leads to them where they are now.
  await press("r");
  await page.getByText("4 drafts not sent.").waitFor();
  assert.ok(await page.getByRole("button", { name: "Record response" }).isVisible());
  await button("Show in Feedback").click();
  const listed = page.locator(".feedbackRows button").filter({ hasText: "Draft" });
  assert.equal(await listed.count(), 4);
  assert.equal(await listed.filter({ hasText: "Outdated" }).count(), 0);
  await listed.filter({ hasText: "Old side" }).click();
  assert.equal(await field.inputValue(), "Old side");
  await page.locator(".blurbTitle b").getByText("base line 21").waitFor();
  await press("Escape");
  await field.waitFor({ state: "detached" });
  // The old side of a renamed file, whichever name its place has.
  for (const key of ["c", "p"]) {
    assert.equal(await opens(key, "row20 = 20", "base"), "Old side", key);
    await press("Escape");
  }
  // Beside the comment that stands on both sides, the first click opens the draft.
  await button("Compare with").click();
  await page.locator(".picker button").filter({ hasText: "Revision 1" }).first().click();
  await button("Submitted").waitFor();
  await button("Unified").click();
  await page.locator(".code:not(.split) .source").first().waitFor();
  await page.locator(".code .row").filter({ hasText: "row9 =" }).locator(".marker.draft").click();
  assert.equal(await field.inputValue(), "Beside a comment");
  await press("Escape");
  await button("Submitted").click();
  await button("Submitted").waitFor({ state: "detached" });
  // With two drafts from elsewhere on a line, the key takes them in turn.
  lines.push("added(2);\n");
  revise(lines.join(""));
  await revision(3);
  await row("added(2)").waitFor({ state: "attached" });
  await page.locator(".code .marker.draft").first().waitFor();
  const both = [await opens("c", "row5 =")];
  await press("Escape");
  both.push(await opens("c", "row5 ="));
  await press("Escape");
  assert.deepEqual(both.toSorted(), ["From the first\nin two lines", "From the second"]);
  // In a withdrawn review a draft can be read and discarded, and not posted. One
  // that is being written stays in its box.
  await opens("c", "row12 =");
  await page.keyboard.type("Half");
  agent("withdraw", { review_id });
  await page.locator(".top .response").filter({ hasText: "withdrawn" }).waitFor();
  await page.keyboard.type(" and the rest");
  assert.equal(await field.inputValue(), "Half and the rest");
  await page.locator(".blurb").getByText("This review was withdrawn.").waitFor();
  await press("Escape");
  await page.locator(".code .marker.draft").first().click();
  assert.match(await field.inputValue(), /^From the /);
  assert.ok(await page.locator(".blurbActions .primary").isDisabled());
  await field.fill("");
  await press("Escape");
  // Beyond the limit the explorer says that a new file can be a renamed one.
  const limit = (value) => change(page, "git.rename_pairs", value);
  await limit(0);
  await page.reload();
  await revision(1);
  await page.locator(".hint").getByText("There may be more renames").waitFor();
  await limit(1_000_000);
}

export async function feedbackList(page, root, { agent }) {
  const repo = join(root, "thread-test");
  const path = "backoff.js";
  const file = join(repo, path);
  const code = [
    "export function delay(attempt) {",
    "  const initial = 500;",
    "  const ceiling = 30000;",
    "  return Math.min(ceiling, initial * 2 ** attempt);",
    "}",
  ].join("\n");
  writeFileSync(file, code);
  const deleted = "selection-peek.js";
  const removed = join(repo, deleted);
  const original = readFileSync(removed);
  let review;
  try {
    unlinkSync(removed);
    review = agent("submit", {
      repo,
      head: "WORKTREE",
      base: "HEAD",
      title: "Cap retry delays",
      mode: "non_blocking",
      items: [{ path }, { path: deleted }],
    });
  } finally {
    writeFileSync(removed, original);
  }
  const { review_id, url } = review;
  const press = (key) => page.keyboard.press(key);
  const source = (text) => page.locator(".code .source").filter({ hasText: text }).first();
  const list = page.getByRole("listbox", { name: "Feedback" });
  const rows = list.getByRole("option");
  const field = page.locator(".blurb textarea");
  const topic = page.locator(".blurbTitle");
  const button = (name) => page.getByRole("button", { name, exact: true });
  const send = async (text, body, key) => {
    await source(text).hover();
    await press(key);
    await field.fill(body);
    await field.press("Control+Enter");
    if (key === "p") {
      await page.getByText("You · Push").waitFor();
      await press("Escape");
    }
    await field.waitFor({ state: "detached" });
  };
  try {
    await page.goto(url);
    await source("function delay").waitFor();
    await page.locator(".code").focus();
    await press("t");
    await list.waitFor();
    // Large text in a narrow window does not make the menu scroll sideways.
    const viewport = page.viewportSize();
    if (viewport) {
      await page.setViewportSize({ width: 320, height: 700 });
      const wider = await page.locator(".feedbackMenu").evaluate((menu) => {
        const { style } = document.documentElement;
        const before = style.getPropertyValue("--interface-scale");
        style.setProperty("--interface-scale", "1.5");
        const wider = menu.scrollWidth - menu.clientWidth;
        style.setProperty("--interface-scale", before);
        return wider;
      });
      assert.equal(wider, 0);
      await page.setViewportSize(viewport);
    }
    await press("Escape");
    assert.ok(await page.locator(".code").evaluate((el) => el === document.activeElement));
    await source("function delay").hover();
    await press("c");
    await field.fill("Still editing");
    await press("Tab");
    await press("Tab");
    const post = page.locator(".blurbActions .primary");
    const focused = (el) => el === document.activeElement;
    assert.ok(await post.evaluate(focused));
    // A letter goes to the comment, also from a button of its box.
    const listFromBox = async () => {
      await press("Control+Shift+p");
      await page.getByLabel("Find a command").fill("Feedback");
      await press("Enter");
      await list.waitFor();
    };
    await listFromBox();
    await press("Escape");
    assert.ok((await post.isVisible()) && (await post.evaluate(focused)));
    assert.equal(await field.inputValue(), "Still editing");
    await field.fill("");
    await press("Escape");
    await page.locator(".feedbackButton").click();
    await page.getByLabel("Hold until I publish").click();
    await page.locator(".feedbackButton").filter({ hasText: "Holding" }).waitFor();
    await press("Escape");
    await send("initial =", "Nmae this value.", "c");
    // A held comment opens again with its text, from its mark and from the list.
    await page.locator(".code .marker.held").click();
    assert.equal(await field.inputValue(), "Nmae this value.");
    await field.fill("Name this value in milliseconds.");
    await field.press("Control+Enter");
    await field.waitFor({ state: "detached" });
    await send("function delay", "Never mind", "c");
    await press("t");
    await rows.filter({ hasText: "Never mind" }).click();
    assert.equal(await field.inputValue(), "Never mind");
    await button("Discard").click();
    await page.locator(".feedbackButton").filter({ hasText: "1 held" }).waitFor();
    assert.equal(await field.count(), 0);
    await send("ceiling =", "Should this limit be configurable?", "p");
    await send("Math.min", "How long is the first retry delayed?", "p");
    await press("t");
    await rows.nth(2).filter({ hasText: "Push · " }).waitFor();
    assert.match(await rows.first().textContent(), /Held/);
    const thread_id = agent("wait", { reviews: [review_id], until: "push" }).events.at(-1).thread
      .id;
    agent("reply", {
      thread_id,
      claim: true,
      body: "The first retry waits 500 ms. The delay then doubles up to 30 seconds.",
    });
    await rows.nth(2).filter({ hasText: "Answered" }).waitFor();
    assert.match(await rows.nth(1).textContent(), /Push · /);
    await press("ArrowDown");
    await press("j");
    await press("Enter");
    await topic.filter({ hasText: "head line 4" }).waitFor();
    await page
      .locator(".reply")
      .filter({ hasText: "Answer" })
      .filter({ hasText: "500 ms" })
      .waitFor();
    await button("Resolve").click();
    await page.locator(".threadState strong").filter({ hasText: "Resolved" }).waitFor();
    // The list says where each comment is that the footer counts as held.
    await field.fill("Is that per client?");
    await field.press("Control+Enter");
    await field.waitFor({ state: "detached" });
    // The reader is still at the entry that the comment is on.
    assert.ok(await button("Check off and next").isEnabled());
    await press("t");
    assert.equal(await rows.count(), 2);
    await button("Resolved (1)").click();
    const current = list.locator(".current");
    await current.getByText("Resolved · 1 held", { exact: true }).waitFor();
    await press("Home");
    await current.getByText("Held", { exact: true }).waitFor();
    await button("Comment on file").focus();
    await press("End");
    await current.getByText("Resolved · 1 held", { exact: true }).waitFor();
    assert.ok(await list.evaluate(focused));
    await button("Publish held comments (2)").waitFor();
    await press("Enter");
    await button("Reopen").click();
    await button("Resolve").waitFor();
    await press("Escape");
    // It is an agent's turn then. What the agent does to it leaves the row in its place.
    await press("t");
    await rows.nth(2).getByText("Sent · 1 held", { exact: true }).waitFor();
    agent("reply", { thread_id, state: "addressed" });
    await rows.nth(2).getByText("Addressed · 1 held", { exact: true }).waitFor();
    agent("reply", { thread_id, state: "resolved" });
    await rows.nth(2).getByText("Resolved · 1 held", { exact: true }).waitFor();
    await press("Escape");
    // One that was folded away shows at once, and the choice stays on its row.
    await press("t");
    await button("Resolved (1)").waitFor();
    const chosen = await current.textContent();
    await button("Resolved (1)").focus();
    agent("reply", { thread_id, state: "open" });
    await rows.first().getByText("Answered · 1 held", { exact: true }).waitFor();
    assert.equal(await current.textContent(), chosen);
    assert.equal(await button("Resolved (1)").count(), 0);
    assert.ok(await list.evaluate(focused));
    await press("Escape");
    for (const layout of ["Split", "New only", "Unified"]) {
      await button(layout).click();
      await source("Math.min").waitFor();
      await press("t");
      // What needs the person comes first.
      await rows.first().filter({ hasText: "Answered" }).click();
      await topic.filter({ hasText: "head line 4" }).waitFor();
      await press("Escape");
    }
    // Published while it is being changed, it stays as it was, and the text is kept.
    await press("t");
    await rows.first().click();
    assert.equal(await field.inputValue(), "Is that per client?");
    await field.fill("Is that per client or per call?");
    await page.evaluate(async (review_id) => {
      const { owner } = await import("/session.js");
      await owner("publish", { review_id });
    }, review_id);
    await page.getByText("This comment is no longer held.").waitFor();
    assert.equal(await field.inputValue(), "Is that per client or per call?");
    await page.locator(".reply").filter({ hasText: "Is that per client?" }).waitFor();
    await field.fill("");
    await press("Escape");

    await press("t");
    await page.getByLabel("Hold until I publish").click();
    await page.locator(".feedbackButton").filter({ hasNotText: "Holding" }).waitFor();
    await press("Escape");
    const postOn = async (scope, text) => {
      await press("t");
      await button(`Comment on ${scope}`).click();
      await field.fill(text);
      await field.press("Control+Enter");
      await field.waitFor({ state: "detached" });
    };
    const choose = async (text, label) => {
      await press("t");
      await rows.filter({ hasText: text }).click();
      await topic.getByText(label, { exact: true }).waitFor();
    };
    await postOn("review", "Whole change");
    await choose("Whole change", "Whole review");
    await source("function delay").waitFor();
    // Nothing in the box after its empty field takes the focus, so Tab leaves the box.
    await press("Tab");
    await page.evaluate(() => new Promise((done) => setTimeout(done, 50)));
    assert.equal(await field.evaluate(focused), false);
    await field.focus();
    await press("Escape");
    // Opened again from Feedback while its post is under way, it closes with that.
    const posted = Promise.withResolvers();
    await page.route("**/owner/comment", (route) => posted.promise.then(() => route.continue()));
    await routesApply(page);
    await press("t");
    await button("Comment on review").click();
    await field.fill("Sent once");
    await field.press("Control+Enter");
    await press("Escape");
    await press("t");
    await rows.filter({ hasText: "Sent once" }).click();
    assert.equal(await field.inputValue(), "Sent once");
    posted.resolve();
    await field.waitFor({ state: "detached" });
    await page.unroute("**/owner/comment");
    await postOn("file", "Retry policy file");
    // Choosing another thread must leave the original draft on its line.
    const push = page.getByRole("checkbox", { name: "Push" });
    for (const kind of ["comment", "push", "reply"]) {
      const line = kind === "reply" ? "Math.min" : "function delay";
      if (kind === "reply") {
        await choose("How long", /head line 4$/);
      } else {
        await source(line).hover();
        await press(kind === "push" ? "p" : "c");
      }
      const draft = `Unfinished ${kind}`;
      await field.fill(draft);
      for (const method of ["click", "Enter"]) {
        await post.focus();
        await listFromBox();
        const other = rows.filter({ hasText: "Should this limit" });
        if (method === "click") await other.click();
        else {
          const all = await rows.allTextContents();
          for (const text of all) {
            if (text.includes("Should this limit")) break;
            await press("ArrowDown");
          }
          await press("Enter");
        }
        await page.locator(".reply").filter({ hasText: "Should this limit" }).waitFor();
        await press("Escape");
        await source(line).hover();
        await press("c");
        assert.equal(await field.inputValue(), draft);
        if (kind !== "reply") assert.equal(await push.isChecked(), kind === "push");
      }
      if (kind === "push") await push.uncheck();
      await field.fill("");
      await press("Escape");
    }
    await page.goto(review.items[1].url);
    await source("function twice").waitFor();
    await postOn("file", "Why was this helper removed?");
    for (const layout of ["Unified", "Split", "New only"]) {
      await button(layout).click();
      await choose("Why was this helper removed?", deleted);
      await source("function twice").waitFor();
      assert.equal(
        await button(layout === "New only" ? "Split" : layout).getAttribute("aria-pressed"),
        "true",
      );
      await press("Escape");
      await choose("Retry policy file", path);
      await source("function delay").waitFor();
      assert.equal(await button(layout).getAttribute("aria-pressed"), "true");
      await press("Escape");
    }
    await button("Unified").click();
    // Unsent text goes along to a newer revision, a reply as well.
    await choose("How long", /head line 4$/);
    await field.fill("Unsent reply");
    await press("Escape");
    await source("function delay").hover();
    await press("c");
    await field.fill("Unsent comment");
    await press("Escape");
    await press("t");
    await button("Comment on file").click();
    await field.fill("Unsent on file");
    await press("Escape");
    writeFileSync(file, `// Retry policy\n${code}`);
    agent("revise", { review_id, head: "WORKTREE", notes: "Label the policy" });
    await page.locator(".top .link").filter({ hasText: "newer revision 2" }).click();
    await source("Retry policy").waitFor();
    await press("Control+p");
    await page
      .getByLabel("Find a file", { exact: true })
      .filter({ visible: true })
      .last()
      .fill("selection-peek");
    await page.locator(".finder .option").first().click();
    await source("function twice").waitFor();
    await press("t");
    await rows.filter({ hasText: "How long" }).filter({ hasText: "Moved" }).waitFor();
    // The draft of the reply leads to its discussion.
    await rows.filter({ hasText: "Unsent reply" }).click();
    await topic.filter({ hasText: "head line 5" }).waitFor();
    await source("Math.min").waitFor();
    assert.equal(await field.inputValue(), "Unsent reply");
    await field.fill("");
    await press("Escape");
    // The file does not wait for the places of its drafts.
    await page
      .locator(".code .row")
      .filter({ hasText: "function delay" })
      .locator(".marker.draft")
      .waitFor();
    await source("function delay").hover();
    await press("c");
    assert.equal(await field.inputValue(), "Unsent comment");
    await press("Escape");
    // A refresh leaves an open box on the lines it was opened on.
    await source("function delay").click({ position: { x: 200, y: 5 } });
    await press("Shift+ArrowDown");
    await press("c");
    await topic.filter({ hasText: "head lines 2–3" }).waitFor();
    const placed = async (act) => {
      const answer = page.waitForResponse("**/owner/place_drafts");
      await act();
      await (await answer).finished();
      await page.evaluate(
        () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
      );
    };
    await placed(() => agent("add-items", { review_id, revision: 2, items: [{ path }] }));
    await topic.filter({ hasText: "head lines 2–3" }).waitFor();
    assert.equal(await field.inputValue(), "");
    await press("Escape");
    await press("Escape");
    // Compared with the revision they were written on, they open on the new
    // side too, once it is placed. On the old side the draft is at its own line.
    await button("Compare with").click();
    await placed(() =>
      page.locator(".picker button").filter({ hasText: "Revision 1" }).first().click(),
    );
    await button("Submitted").waitFor();
    await button("Split").click();
    const pane = (side) =>
      page.locator(`.code.split [data-side=${side}] .source`).filter({ hasText: "function delay" });
    for (const [side, line] of [
      ["head", 2],
      ["base", 1],
    ])
      for (const key of ["c", "p"]) {
        await pane(side).hover();
        await press(key);
        await topic.filter({ hasText: `${side} line ${line}` }).waitFor();
        assert.equal(await field.inputValue(), "Unsent comment", `${key} on the ${side} side`);
        await press("Escape");
      }
    await pane("head").hover();
    await press("c");
    await field.fill("");
    await press("Escape");
    await press("t");
    await button("Comment on file").click();
    assert.equal(await field.inputValue(), "Unsent on file");
    await field.fill("");
    await press("Escape");
    await button("Unified").click();
    await button("Submitted").click();
    await button("Submitted").waitFor({ state: "detached" });
    await press("t");
    await rows.filter({ hasText: "How long" }).click();
    await button("Open original").click();
    await topic.filter({ hasText: "head line 4" }).waitFor();
    await press("Escape");
    // An agent can leave out the side.
    agent("thread start", {
      review_id,
      revision: 2,
      anchor: { path, lines: [5, 5] },
      body: `Is this right?${"\n\nA long explanation.".repeat(40)}`,
    });
    writeFileSync(file, "// Replaced\n");
    agent("revise", { review_id, head: "WORKTREE", notes: "Remove old implementation" });
    await page.locator(".top .link").filter({ hasText: "newer revision 3" }).click();
    await source("Replaced").waitFor();
    await press("t");
    // Its lines are gone, and the file has only one left.
    await rows.filter({ hasText: "Why was this helper" }).click();
    await source("function twice").waitFor();
    await press("Escape");
    await press("t");
    await rows.filter({ hasText: "How long" }).filter({ hasText: "Outdated" }).click();
    await page.locator(".threadLog pre").filter({ hasText: "Math.min" }).waitFor();
    assert.ok(await source("Replaced").isVisible());
    await press("Escape");
    await choose("Is this right?", /head line 5$/);
    // The conversation makes room for what is written.
    await field.fill("Long\n".repeat(80));
    const height = await field.evaluate((n) => n.offsetHeight / innerHeight);
    assert.ok(height > 0.3, `${height} of the window`);
    await field.fill("");
    await press("Escape");
  } finally {
    agent("withdraw", { review_id });
    unlinkSync(file);
  }
}

// What the list, a mark and the box say of who has a push, from the agent that gets it
// to the end of the review.
export async function whoHasIt(page, { agent, path }) {
  const { review_id, url } = agent("submit", {
    repo: ".",
    head: "HEAD",
    base: "HEAD~1",
    title: "Who has a push",
    mode: "non_blocking",
    items: [{ path }],
  });
  const comment = (side, line, body, push = false) =>
    page.evaluate(
      async (input) => {
        const { owner } = await import("/session.js");
        return (await (await owner("comment", input)).json()).thread_id;
      },
      { review_id, revision: 1, anchor: { path, side, lines: [line, line] }, body, push },
    );
  await page.goto(url);
  const code = page.locator(".code");
  await code.locator(".source").filter({ hasText: "label 2" }).first().waitFor();
  const thread_id = await comment("head", 6, "Who reads this?", true);
  await page.locator(".feedbackButton").click();
  const row = page
    .getByRole("listbox", { name: "Feedback" })
    .getByRole("option")
    .filter({ hasText: "Who reads this?" });
  const stands = (text) => row.locator("strong").getByText(text, { exact: true }).waitFor();
  const sign = () => row.locator(".sign-of").getAttribute("data-kind");
  await stands("Push · for the next agent");
  assert.equal(await sign(), "push");
  // The agent has it from the moment its wait returns it.
  const name = "a-session-with-a-name-of-more-than-fifty-characters";
  agent("wait", { reviews: [review_id], until: "push" }, name);
  await stands(`Push · received by ${name}`);
  assert.equal(await sign(), "received");
  await code.locator(".marker.received").waitFor();
  // The name leaves the place its room, and can be read in full.
  const wide = await row.evaluate((el) => {
    const [place, state] = ["small", "strong"].map((s) => el.querySelector(s));
    return [place.clientWidth / el.clientWidth, state.title];
  });
  assert.ok(wide[0] > 0.4, `the place has ${wide[0]} of the row`);
  assert.equal(wide[1], `Push · received by ${name}`);
  agent("reply", { thread_id, claim: true }, name);
  await stands(`Taken by ${name}`);
  await page.keyboard.press("Escape");

  // A mark with a count shows where they stand, by its shape and whether it is filled.
  const two = [await comment("head", 10, "One"), await comment("head", 10, "Two")];
  const looks = [];
  const look = async (kind) => {
    const mark = code.locator(`.marker.${kind} > .sign-of`).filter({ hasText: "2" });
    await mark.waitFor();
    const [shape, fits] = await mark.evaluate((el) => {
      const before = getComputedStyle(el, "::before");
      const range = document.createRange();
      range.selectNodeContents(el);
      const [box, count] = [el, range].map((at) => at.getBoundingClientRect());
      const { content, clipPath, backgroundImage } = before;
      const room = (Number.parseFloat(before.width) || 0) + count.width;
      const fill = getComputedStyle(el).backgroundColor;
      const drawn = content === "none" ? "" : clipPath + backgroundImage;
      return [`${drawn} on ${fill}`, room < box.width];
    });
    assert.ok(fits, `the count and the shape of ${kind} are wider than the mark`);
    looks.push(shape);
  };
  await look("comment");
  two.push(await comment("head", 10, "Three", true), await comment("head", 11, "Four", true));
  await code.locator(".marker.push").filter({ hasText: "3" }).waitFor();
  two.push(await comment("head", 11, "Five", true));
  await look("push");
  agent("wait", { reviews: [review_id], until: "push" }, name);
  await look("received");
  agent("reply", { thread_id: two[3], claim: true }, name);
  // One of them has more to wait for than the other.
  await code.locator(".marker.received").filter({ hasText: "2" }).waitFor();
  agent("reply", { thread_id: two[4], claim: true }, name);
  await look("taken");
  assert.equal(new Set(looks).size, 4, looks.join("\n"));

  // An unchanged line in Unified has the comments of both sides, and the sign of the one
  // that needs the person.
  const old = await comment("base", 7, "On the old side");
  const done = await comment("head", 7, "On the new side");
  agent("reply", { thread_id: old, body: "Please look" });
  agent("reply", { thread_id: done, state: "resolved" });
  const both = code.locator(".marker.answered").filter({ hasText: "2" });
  await both.waitFor();
  await both.click();
  await page.locator(".reply").filter({ hasText: "Please look" }).waitFor();
  await page.keyboard.press("Escape");

  // So does the command that opens the comment on a line.
  const settled = await comment("head", 9, "Settled");
  const next = await comment("head", 9, "Not settled");
  agent("reply", { thread_id: settled, state: "resolved" });
  agent("reply", { thread_id: next, body: "Your turn" });
  await code.locator(".marker.answered").nth(1).waitFor();
  await code.locator(".source").filter({ hasText: "label 5" }).first().hover();
  await page.keyboard.press("Control+Shift+p");
  await page.getByLabel("Find a command").fill("Open thread");
  await page.keyboard.press("Enter");
  await page.locator(".reply").filter({ hasText: "Your turn" }).waitFor();
  await page.keyboard.press("Escape");

  // Nobody works on it once the review has ended.
  agent("withdraw", { review_id });
  await page.locator(".feedbackButton").click();
  await stands("Push");
  assert.equal(await sign(), "push");
  await page.keyboard.press("Escape");
}
