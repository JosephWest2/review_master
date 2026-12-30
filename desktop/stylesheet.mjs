import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, join } from "node:path";
import { mac } from "./installation.mjs";
import { frames, point, rowGap } from "./navigation.mjs";

// A person's own stylesheet, edited in the settings window and in its file.
// `openPlain` opens the launcher or a review with `rvw open --without-stylesheet`.
export async function ownStylesheet(page, repo, env, rvw, openPlain) {
  const settings = mac ? join(env.HOME, "Library/Application Support") : env.XDG_CONFIG_HOME;
  const file = join(settings, "review-master", "style.css");
  mkdirSync(dirname(file), { recursive: true });
  mkdirSync(join(repo, ".review-master"), { recursive: true });
  const run = (binary, args, input) =>
    execFileSync(binary, args, {
      cwd: repo,
      env: { ...env, RVW_SESSION: "stylesheet-test" },
      encoding: "utf8",
      input,
      timeout: 15000,
    });
  const git = (...args) =>
    run("git", ["-c", "user.name=Example", "-c", "user.email=example@example.invalid", ...args]);
  const put = (name, text) => writeFileSync(join(repo, name), text);
  // In one step, as a reader can see a file that is still being written.
  const write = (text) => {
    writeFileSync(`${file}.new`, text);
    renameSync(`${file}.new`, file);
  };
  // The repository brings a stylesheet of its own and asks for it.
  const theirs = ":root { --strong: rgb(9, 9, 9); }";
  put(".review-master/config.toml", `[viewer]\nstylesheet = "${theirs}"\n`);
  put(".review-master/style.css", theirs);
  for (let i = 0; i < 2500; i++) put(`${i}`, "");
  const lines = Array.from({ length: 5000 }, (_, i) => `const pear${i} = weigh(${i});`);
  const code = (weigh) =>
    put("pears.js", `${weigh}\n${lines.join("\n")}\n// ${"long ".repeat(30)}\n`);
  code("function weigh(n) { return -n; }");
  put("steps.md", "# Steps\n\n```mermaid\nflowchart LR\nPick --> Weigh\n```\n");
  git("init", "-q", "-b", "main");
  git("add", ".");
  git("commit", "-qm", "Pears");
  code("function weigh(n) { return n; }");
  git("commit", "-qam", "Weigh");
  const submitted = run(
    rvw,
    ["submit", "--input", "-", "--json"],
    JSON.stringify({
      repo,
      head: "HEAD",
      base: "HEAD~1",
      mode: "non_blocking",
      items: [{ path: "pears.js" }, { path: "steps.md", note: "Weigh the pears." }],
    }),
  );
  const review = JSON.parse(submitted);

  // Requests that leave the window, and those its policy stopped.
  const reached = [];
  const server = createServer((request, response) => {
    reached.push(request.url);
    response.end();
  }).listen(0, "127.0.0.1");
  await once(server, "listening");
  const away = `http://127.0.0.1:${server.address().port}`;
  const stopped = () => page.evaluate(() => window.stopped);
  const watch = await page.addInitScript(() => {
    window.stopped = [];
    document.addEventListener("securitypolicyviolation", (e) => stopped.push(e.blockedURI));
  });

  const area = (name) => page.locator(`[data-area="${name}"]`);
  // What the window draws, awaited until it is so.
  const drawn = (selector, property, value) =>
    page.waitForFunction(
      ([selector, property, value]) => {
        const el = document.querySelector(selector);
        return el && getComputedStyle(el).getPropertyValue(property) === value;
      },
      [selector, property, value],
    );
  const spacing = (px) =>
    page.waitForFunction((px) => {
      const [first, second] = document.querySelectorAll(".code .row");
      return second?.getBoundingClientRect().top - first?.getBoundingClientRect().top === px;
    }, px);
  const bar = '[data-area="top-bar"]';
  const pane = page.locator('.code[aria-label="pears.js"]');
  const open = async (item = 0) => {
    await page.goto(review.items[item].url);
    await page.locator("#root > *").first().waitFor({ state: "attached" });
  };

  try {
    await open();
    await pane.locator(".source").first().waitFor();
    const strong = await page.evaluate(() =>
      getComputedStyle(document.documentElement).getPropertyValue("--strong"),
    );
    assert.ok(!strong.includes("9, 9, 9"));

    // Written in any editor. What loads something is refused, and what is
    // wrong takes nothing else with it.
    const outside = `@import url("${away}/import.css");
      @font-face { font-family: Pears; src: url("${away}/font.woff2"); }
      :root { --paper: rgb(1, 2, 3); --line-spacing: pears; }
      %% { color: red; }
      header { padding-left: 33px; }
      [data-area="side-panel"] { background: rgb(8, 9, 10); }
      .code { line-height: 31px; }
      ${bar} { color: rgb(4, 5, 6); border-color: nonsense; font-family: Pears;
        background: url("${away}/url.png"), image-set("${away}/set.png" 1x), url("data:image/gif;base64,");
        cursor: url("${away}/cursor.png"), auto; filter: url("${away}/filter.svg#f"); }`;
    write(outside);
    await drawn(":root", "background-color", "rgb(1, 2, 3)");
    // The window's frame follows, also when no setting changed with it.
    await page.locator('meta[name="theme-color"][content="rgb(1, 2, 3)"]').waitFor({
      state: "attached",
    });
    await drawn(bar, "color", "rgb(4, 5, 6)");
    // Both lists of the panel are on its own background.
    await drawn('[data-area="side-panel"]', "background-color", "rgb(8, 9, 10)");
    for (const list of ["reading-list", "file-explorer"])
      await drawn(`[data-area="${list}"]`, "background-color", "rgba(0, 0, 0, 0)");
    await drawn(":root", "--line-spacing", "1");
    await spacing(31);
    await drawn(bar, "padding-left", "33px");
    await page.waitForFunction(() => window.stopped.length >= 4);
    const blocked = await stopped();
    for (const name of ["font.woff2", "url.png", "set.png", "data"])
      assert.ok(
        blocked.some((uri) => uri.includes(name)),
        `${name} in ${blocked}`,
      );
    assert.deepEqual(reached, []);

    // Each area that is on screen then goes by its name.
    const named = async (...names) => {
      for (const name of names) await area(name).first().waitFor({ state: "attached" });
    };

    // The frame that draws diagrams has none of it.
    await open(1);
    await page.locator(".code .source").first().waitFor();
    await page.keyboard.press("m");
    await page.locator(".md-diagram canvas").first().waitFor({ timeout: 11_000 });
    const frame = page.frames().find((frame) => frame.url().endsWith("/diagram.html"));
    assert.deepEqual(
      await frame.evaluate(() => [
        document.adoptedStyleSheets.length,
        getComputedStyle(document.documentElement).getPropertyValue("--paper"),
      ]),
      [0, ""],
    );
    await named("toolbar", "status-bar", "notices", "note", "document");
    await page.keyboard.press("i");
    await named("summary");
    await page.keyboard.press("Escape");

    // The font alone can give the height of a line.
    write(".code { font: 20px monospace; line-height: normal; } .tree { line-height: normal; }");
    await open();
    await drawn(".code", "line-height", "normal");
    await page.waitForFunction(() => {
      const [first, second] = document.querySelectorAll(".code .row");
      const step = second?.getBoundingClientRect().top - first?.getBoundingClientRect().top;
      return step > 20 && step < 30;
    });
    await page.waitForFunction(() => {
      const [first, second] = document.querySelectorAll(".tree .file");
      const gap = second?.getBoundingClientRect().top - first?.getBoundingClientRect().bottom;
      return Math.abs(gap) < 1 && getComputedStyle(first).lineHeight === "normal";
    });

    // Nothing draws every line, file or use, however little room each has.
    const few = async (part, least = 1) => {
      await page.locator(part).nth(least).waitFor({ state: "attached" });
      const count = await page.locator(part).count();
      assert.ok(count < 2200, `${count} ${part}`);
    };
    write(`.code, .canvas, .tree {
      line-height: 0; height: 90000px; flex: none; contain: none; overflow: visible;
    }`);
    await open();
    await drawn(".code", "line-height", "0px");
    await few(".code .row", 1500);
    await few(".file", 1500);
    write(`:root { --interface-scale: 0; } .code { font: 13px / 18px monospace; }
      [data-area="second-pane"] { width: 321px; height: 321px; }`);
    await spacing(18);
    await point(page, "pear7 ", "weigh");
    await page.keyboard.press("w");
    await few(".usagePanel .results button");
    await page.keyboard.press("Escape");
    await point(page, "pear7 ", "weigh");
    await page.keyboard.press("v");
    await named("second-pane");
    // Its size wins over the one from dragging the edge.
    const place = await page.locator(".panes").getAttribute("data-place");
    const side = place === "bottom" ? "height" : "width";
    await drawn('[data-area="second-pane"]', side, "321px");
    await page.keyboard.press("q");
    await page.keyboard.press("Control+f");
    await named("find-bar");
    await page.keyboard.press("Escape");

    // Rules that would move lines leave them where they are counted, so the
    // line under the pointer is the one that is copied and commented on.
    write(`:has(.code), .code { scale: 0.5; }
      .code .block, .code .row { transform: translateY(4lh) !important; }
      .code { padding-top: 80px; pointer-events: none; }
      @layer app { #source .row { margin-top: 60px !important; } }
      .code .row { max-height: 3px; margin-top: 45px; top: 45px !important; height: 3lh !important;
        overflow: visible !important; }
      .code .row::after { content: ""; position: absolute; inset: 0 0 -4lh; }
      .code.split [data-side="base"] { order: 1; }
      .code .t-keyword { letter-spacing: 20px; }
      .code .t-comment { letter-spacing: 3px; }`);
    const spaced = () => drawn(".code .t-keyword", "letter-spacing", "20px");
    await open();
    await pane.locator(".source").first().waitFor();
    await spaced();
    await drawn(".code .row", "overflow-y", "clip");
    // Each line is as tall as the step to the next.
    const [height, step] = await pane.evaluate((code) => {
      const [a, b] = [...code.querySelectorAll(".row")].map((row) => row.getBoundingClientRect());
      return [a.height, b.top - a.top];
    });
    assert.ok(Math.abs(height - step) < 1, `${height} px in a step of ${step} px`);
    await page.evaluate(() => {
      navigator.clipboard.write = async ([item]) => {
        window.copied = await (await item.getType("text/plain")).text();
      };
    });
    await pane.evaluate((code) => code.scrollTo(0, 1020));
    // The first line that is drawn in full.
    const first = await (
      await page.waitForFunction(() => {
        const box = document.querySelector(".code").getBoundingClientRect();
        for (const row of document.querySelectorAll(".code .row")) {
          const { top, bottom } = row.getBoundingClientRect();
          const pear = Number(/pear(\d+)/.exec(row.textContent)?.[1]);
          if (top >= box.top && top < box.top + 40 && pear > 20)
            return { pear, x: box.right - 40, y: (top + bottom) / 2 };
        }
      })
    ).jsonValue();
    await page.mouse.click(first.x, first.y);
    await page.keyboard.press("l");
    await page.waitForFunction(() => window.copied);
    const copied = await page.evaluate(() => window.copied);
    assert.ok(copied.includes(`pears.js:${first.pear + 2} `), `${copied} for ${first.pear}`);
    // Near the start of the line, as half of a small window cuts off the rest.
    const name = `pear${first.pear + 3}`;
    await point(page, `${name} `, name);
    await page.keyboard.press("c");
    const title = page.locator(".blurbTitle b");
    await title.waitFor();
    assert.match(await title.textContent(), new RegExp(`\\b${first.pear + 5}$`));
    await page.keyboard.press("Escape");
    await title.waitFor({ state: "detached" });
    // A side is the one that is drawn under the pointer.
    const unified = !(await page.locator(".code.split").count());
    if (unified) await page.keyboard.press("s");
    await page.locator(".code.split").waitFor();
    await point(page, `${name} `, name);
    if (unified) await page.keyboard.press("s");
    // The end of a long line is in reach.
    await pane.evaluate((code) => code.scrollTo(0, code.scrollHeight));
    const long = pane.locator("[data-side=head] .source").filter({ hasText: "long long" });
    await long.waitFor();
    await frames(page);
    const hidden = await long.evaluate((line) => {
      const { right } = line.getBoundingClientRect();
      const wheel = { deltaX: 9999, clientX: right - 1, bubbles: true, cancelable: true };
      line.dispatchEvent(new WheelEvent("wheel", wheel));
      return line.querySelector(".ink").getBoundingClientRect().right - right;
    });
    assert.ok(hidden <= 0, `${hidden} px of the longest line are out of reach`);

    // Edited in the settings window, with the notice and Undo of a setting.
    const dialog = area("settings");
    const edit = async () => {
      await page.getByRole("button", { name: "Settings", exact: true }).click();
      await dialog.getByRole("searchbox").fill("viewer.stylesheet");
    };
    await edit();
    const field = dialog.locator("textarea.css");
    const before = readFileSync(file, "utf8");
    assert.equal(await field.inputValue(), before);
    await field.fill(
      '[data-area="settings"] { border-color: rgb(7, 8, 9); } i { color: red !important; display: block !important; transition: color 9s !important; }',
    );
    await field.press("Tab");
    await drawn('[data-area="settings"]', "border-top-color", "rgb(7, 8, 9)");
    assert.match(readFileSync(file, "utf8"), /7, 8, 9/);
    // A colour picker still shows its setting's own colour.
    await dialog.getByRole("searchbox").fill("comparisons");
    assert.notEqual(await dialog.getByLabel("Pick Added lines").inputValue(), "#ff0000");
    await dialog.getByRole("searchbox").fill("");
    await page.keyboard.press("Escape");
    const notice = page.locator(".messages > *").filter({ hasText: "7, 8, 9" });
    await notice.getByRole("button", { name: "Undo" }).click();
    await spaced();
    assert.equal(readFileSync(file, "utf8"), before);

    // It says when nothing could be read, and the last text stays in use.
    await edit();
    await field.fill("pears");
    await field.press("Tab");
    await dialog.getByText("The browser found no rules").waitFor();
    await drawn(".code .t-keyword", "letter-spacing", "normal");
    write(before);
    await spaced();
    write(Buffer.from([0xff, 0xfe, 0x7b]));
    await dialog.getByText("Cannot read style.css").waitFor();
    await spaced();

    // A setting that the stylesheet decides says so, and no other one does.
    write(":root { --line-spacing: 1.1; }");
    run(rvw, ["config", "set", "viewer.line_spacing=150"]);
    run(rvw, ["config", "set", "viewer.code_scale=110"]);
    await drawn(":root", "--code-scale", "1.1");
    await dialog.getByRole("searchbox").fill("viewer.");
    const decided = dialog.getByRole("button", { name: "Your own CSS", exact: true });
    await decided.click();
    await field.waitFor();
    // It follows light and dark, also while Settings is open.
    write("@media (prefers-color-scheme: light) { :root { --line-spacing: 1.1; } }");
    for (const colorScheme of ["dark", "light", "dark"]) {
      await page.emulateMedia({ colorScheme });
      await dialog.getByRole("searchbox").fill("viewer.line_spacing");
      await decided.waitFor({ state: colorScheme === "light" ? "visible" : "detached" });
    }
    await page.emulateMedia({ colorScheme: null });
    write(":root { --line-spacing: 1.1; }");
    await drawn(":root", "--line-spacing", "1.1");
    // The code is behind the window.
    await frames(page);
    assert.ok((await rowGap(page)) <= 0, "a gap between rows");
    write("");
    await drawn(":root", "--line-spacing", "1.5");
    await dialog.getByRole("searchbox").fill("viewer.line_spacing");
    await dialog.getByRole("spinbutton", { name: "Line spacing" }).waitFor();
    await decided.waitFor({ state: "detached" });
    for (const name of ["line_spacing", "code_scale"])
      run(rvw, ["config", "unset", `viewer.${name}`]);

    // A way back from a rule that hides everything.
    write("* { display: none !important; }");
    await drawn(":root", "display", "none");
    // It applies from the first paint, before any setting has arrived.
    await page.route("**/owner/find_settings", (route) => route.abort());
    await open();
    await drawn(":root", "display", "none");
    await page.unroute("**/owner/find_settings");
    await openPlain();
    await area("launcher").waitFor();
    await openPlain(review.review_id);
    await pane.locator(".source").first().waitFor();
    await open();
    await drawn(":root", "display", "none");
    run(rvw, ["config", "set", "viewer.stylesheet_enabled=false"]);
    await pane.locator(".source").first().waitFor();
    assert.deepEqual(reached, []);
  } finally {
    await watch.dispose();
    server.close();
    run(rvw, ["config", "unset", "viewer.stylesheet_enabled"]);
    if (existsSync(file)) write("");
    run(rvw, ["withdraw", "--input", "-"], JSON.stringify({ review_id: review.review_id }));
  }
}
