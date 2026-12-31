import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, renameSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { changeAndRead } from "./installation.mjs";
import { frames, point } from "./navigation.mjs";
import { routesApply } from "./responses.mjs";

// Moving through code and documents leaves each place as it was, and shows what is
// above the place a jump goes to.
export async function keepsThePlace(page, root, env, rvw) {
  const repo = join(root, "places");
  const options = { cwd: repo, env };
  const git = (...args) => execFileSync("git", args, options);
  const put = (name, lines) => writeFileSync(join(repo, name), `${lines.join("\n")}\n`);
  mkdirSync(repo);
  git("init", "-q", "-b", "main");
  const work = (i) => [
    `// Step ${i} of the work.`,
    i % 3 ? "// Short." : `// ${"This remark wraps. ".repeat(30)}`,
    `export function work${i}() {}`,
    "",
  ];
  const steps = Array.from({ length: 80 }, (_, i) => i);
  put("long.ts", steps.flatMap(work));
  put("other.ts", steps.flatMap(work));
  put("use.ts", ['import { work40, work79 } from "./long";', "work40();", "work79();"]);
  const part = (i) => [`## Part ${i}`, "", "Some words. ".repeat(60), ""];
  put("guide.md", steps.flatMap(part));
  const uneven = (i) => [`## Part ${i}`, "", "Some words. ".repeat(16 + (i % 5) * 24), ""];
  put("uneven.md", steps.slice(0, 60).flatMap(uneven));
  const linked = `${"Some words. ".repeat(200)}[the link](https://example.invalid)`;
  put("link.md", [...steps.slice(0, 20).flatMap(part), linked, "", ...steps.flatMap(part)]);
  const endings = {
    rule: ["---"],
    image: ["![A picture](picture.png)"],
    table: ["| a | b |", "| - | - |", "| 1 | 2 |"],
    code: ["```js", ...steps.map((i) => `step(${i});`), "```"],
    diagram: ["```mermaid", "flowchart TD", "a --> b --> c --> d", "```"],
    html: ["<div>Left out</div>"],
    list: steps.map((i) => `- Entry ${i}`),
  };
  for (const [name, last] of Object.entries(endings))
    put(`${name}.md`, [...steps.flatMap(part), ...last]);
  // The README is a link, as in projects that keep it with their documents.
  mkdirSync(join(repo, "docs"));
  put("docs/start.md", ["# Read this first"]);
  symlinkSync("docs/start.md", join(repo, "README.md"));
  put("LICENSE", ["Permission"]);
  put(
    "tall.ts",
    Array.from({ length: 3000 }, (_, i) => `const tall${i} = ${i};`),
  );
  for (const i of steps) put(`z${i}.txt`, ["Fills the tree."]);
  git("add", ".");
  const who = ["-c", "user.name=Example", "-c", "user.email=test@example.invalid"];
  git(...who, "commit", "-qm", "Places");
  execFileSync(rvw, [repo], options);
  const launch = readFileSync(join(env.HOME, "launch"), "utf8");
  await page.goto(pathToFileURL(launch).href, { waitUntil: "commit" });
  await page.waitForURL((url) => url.hash.startsWith("#explore="));

  const press = (key) => page.keyboard.press(key);
  const code = page.locator(".code");
  const guide = page.locator(".document");
  const shows = (name) => page.locator(`.code[aria-label="${name}"] .source`).first().waitFor();
  const open = async (name) => {
    // The tree has only the rows near its view.
    await page.locator(".tree").evaluate((el) => el.scrollTo(0, 0));
    await page.locator(`.file[data-path="${name}"]`).click();
    if (!name.endsWith(".md")) return shows(name);
    await guide.locator("h2").first().waitFor();
    await frames(page);
  };
  const scroll = async (pane, top) => {
    await pane.evaluate((el, top) => el.scrollTo(0, top), top);
    await frames(page);
  };
  const top = (pane) => pane.evaluate((el) => el.scrollTop);
  const at = async (name, expected, what) => {
    await shows(name);
    await frames(page);
    assert.ok(Math.abs((await top(code)) - expected) <= 1, `${what}: ${await top(code)}`);
  };

  await guide.getByText("Read this first").waitFor();

  // Back and Forward, with the keys and with the buttons of the browser.
  for (const [back, forward] of [
    [() => press("Alt+ArrowLeft"), () => press("Alt+ArrowRight")],
    [() => page.goBack(), () => page.goForward()],
  ]) {
    await open("long.ts");
    await scroll(code, 700);
    await open("other.ts");
    await scroll(code, 1100);
    await back();
    await at("long.ts", 700, "back");
    await scroll(code, 900);
    await forward();
    await at("other.ts", 1100, "forward");
    await page.reload();
    await at("other.ts", 1100, "reload");
    await back();
    await at("long.ts", 900, "back to a place that was scrolled since");
  }

  // A comment stops Back, and what was ahead is still there.
  await open("use.ts");
  await press("Alt+ArrowLeft");
  await shows("long.ts");
  const held = Promise.withResolvers();
  const loads = "**/owner/get_exploration";
  const hold = (route) => held.promise.then(() => route.continue());
  await page.route(loads, hold);
  const asked = page.waitForRequest(loads);
  await page.goBack();
  await asked;
  await code.focus();
  await press("c");
  await page.locator(".blurb textarea").waitFor();
  held.resolve();
  await page.unrouteAll({ behavior: "wait" });
  await press("Escape");
  await press("Alt+ArrowRight");
  await shows("use.ts");

  // The keys go on from a line that was clicked, also where nothing scrolls.
  const blank = (line, more) => {
    const row = code.locator(".row").filter({ hasText: line }).first();
    return row.locator(".source").click({ position: { x: 380, y: 5 }, ...more });
  };
  await blank("work40();");
  await press("ArrowDown");
  await code.locator(".row.active").filter({ hasText: "work79();" }).waitFor();
  // Marked text stays while they scroll, and is still what a comment is for.
  await blank("import {", { position: { x: 2, y: 5 } });
  await blank("work40();", { modifiers: ["Shift"] });
  await press("ArrowDown");
  await press("c");
  await page.locator(".blurb").getByText("use.ts · head lines 1–2").waitFor();
  await press("Escape");
  // Another layout keeps that line for the button, whatever the mouse crosses.
  await blank("work40();");
  await press("y");
  await page.locator(".code.wrap").waitFor();
  const comment = page.locator("footer button").filter({ hasText: "Comment" });
  const { x, y } = await comment.boundingBox();
  await page.mouse.move(x + 5, y + 5, { steps: 20 });
  await comment.click();
  await page.locator(".blurb").getByText("use.ts · head line 2").waitFor();
  await press("Escape");
  await press("y");
  await page.locator(".code:not(.wrap)").waitFor();

  // Going to a line that was out of view is a step too.
  await open("long.ts");
  const goTo = async (line) => {
    await press("Control+g");
    await page.getByRole("dialog", { name: "Go to line" }).locator("input").fill(`${line}`);
    await press("Enter");
    await code.locator(`.row.active[aria-label*="line ${line}"]`).waitFor();
  };
  for (const line of [280, 20]) await goTo(line);
  await press("Alt+ArrowLeft");
  await code.locator('.row.active[aria-label*="line 280"]').waitFor();
  // From a clicked line at an edge the code moves by one line with each key, and not
  // by a jump. The end of line 125 is on a whole pixel, where sums can differ.
  for (const [line, key] of [
    [279, "ArrowUp"],
    [119, "ArrowDown"],
  ]) {
    await goTo(line);
    await blank(`function work${(line - 3) / 4}()`);
    await code.evaluate((el, up) => {
      const row = el.querySelector(".row.active").getBoundingClientRect();
      const box = el.getBoundingClientRect();
      el.scrollTop += up ? row.top - box.top : row.bottom - box.top - el.clientHeight;
    }, key === "ArrowUp");
    await frames(page);
    for (let i = 1; i <= 7; i++) {
      const before = await code.evaluate((el) => el.scrollTop);
      await press(key);
      const next = key === "ArrowUp" ? line - i : line + i;
      await code.locator(`.row.active[data-row="${next - 1}"]`).waitFor();
      const by = await code.evaluate((el, was) => Math.abs(el.scrollTop - was), before);
      assert.ok(by < 30, `${key} to line ${next} moved the code by ${by} px`);
    }
    await page.mouse.move(0, 0);
  }

  // A jump puts its line a third of the way down, also below lines that wrap. The
  // end of the file can be in the way.
  const stands = async (line) => {
    await code.locator(".row.active").filter({ hasText: line }).waitFor();
    await frames(page);
    return code.evaluate((el) => {
      const box = el.getBoundingClientRect();
      const row = el.querySelector(".row.active").getBoundingClientRect();
      const first = document.elementFromPoint(box.left + 200, box.top + 4);
      return { at: (row.top - box.top) / el.clientHeight, above: !!first.closest(".row") };
    });
  };
  for (const wrap of [false, true]) {
    if (wrap) await press("y");
    await open("use.ts");
    await point(page, "work40()", "work40");
    await press("g");
    const { at, above } = await stands("function work40()");
    assert.ok(at > 0.25 && at < 0.35 && above, `${at} of the pane, wrapped: ${wrap}`);
    await press("Alt+ArrowLeft");
    await shows("use.ts");
    await point(page, "work79()", "work79");
    await press("g");
    assert.ok((await stands("function work79()")).at > 0.5);
  }
  await press("y");
  // The next result does not move the code when it is in view already.
  await press("Control+Shift+f");
  await page.locator(".findBar input").first().fill("function work5");
  await page.locator(".locations").filter({ hasText: "other.ts" }).waitFor();
  // A screen reader hears what was found, and each place.
  const heard = (text) => page.getByRole("status").filter({ hasText: text }).waitFor();
  await heard(/^Search · function work5 · 22 places/);
  await press("F8");
  await heard(/^1 \/ 22 · long\.ts line 23$/);
  await press("F8");
  await stands("function work50()");
  const before = await top(code);
  assert.ok(before > 0);
  await press("F8");
  await stands("function work51()");
  assert.equal(await top(code), before);
  await press("Escape");
  await press("Escape");

  // A document takes the keys at once, and its end is the end.
  await open("guide.md");
  await press("PageDown");
  await page.waitForFunction(() => document.querySelector(".document").scrollTop > 100);
  await press("Home");
  assert.equal(await top(guide), 0);
  for (const name of Object.keys(endings)) {
    await open(`${name}.md`);
    await press("End");
    // It is higher than its source, and is drawn later.
    if (name === "diagram") await guide.locator("canvas").waitFor({ timeout: 11_000 });
    await frames(page);
    const left = await guide.evaluate((el) => el.scrollHeight - el.clientHeight - el.scrollTop);
    assert.ok(left < 2 && (await top(guide)) > 1000, `${name}: ${left} px below the end`);
  }
  // A list with the focus keeps its keys.
  await open("guide.md");
  await press("e");
  await page.waitForFunction(() => document.activeElement.matches(".tree"));
  await press("PageDown");
  await page.waitForFunction(() => document.querySelector(".tree").scrollTop > 100);
  await press("t");
  await page.locator(".feedbackMenu").waitFor();
  await page.waitForFunction(() => document.activeElement.closest(".feedbackMenu"));
  await press("PageDown");
  await frames(page);
  await press("Escape");
  assert.equal(await top(guide), 0);
  await scroll(page.locator(".tree"), 0);
  // Find shows the source. Without a jump, closing it brings the document back.
  const heading = () =>
    guide.evaluate((el) => {
      const pane = el.getBoundingClientRect().top;
      const next = [...el.querySelectorAll("h2")].find((h) => h.getBoundingClientRect().top > pane);
      return [next.textContent, Math.round(next.getBoundingClientRect().top - pane)];
    });
  // A heading is near the top, however wide the text is.
  await scroll(guide, 1500);
  await scroll(guide, 1480 + (await heading())[1]);
  const began = await heading();
  // The first such heading that the source shows, and where.
  const headed = (wanted = "Part ") =>
    code.evaluate((el, wanted) => {
      const { left, top } = el.getBoundingClientRect();
      for (let y = 5; ; y += 10) {
        const row = document.elementFromPoint(left + 300, top + y)?.closest(".row");
        if (!row && y > el.clientHeight) return [];
        const [text] = row?.textContent.match(/Part \d+/) ?? [];
        if (text?.startsWith(wanted))
          return [text, Math.round(row.getBoundingClientRect().top - top)];
      }
    }, wanted);
  const number = (text) => Number(text.match(/Part (\d+)/)[1]);
  const turn = async (pane, key = "m") => {
    await press(key);
    await (pane === code ? shows("guide.md") : guide.locator("h2").first().waitFor());
    await frames(page);
  };
  // The source opens at the place that was in view, and back is where it began. After a
  // move the new place counts.
  for (const key of ["m", "c"]) {
    await turn(code, key);
    const first = await headed(began[0]);
    assert.ok(Math.abs(first[1] - began[1]) < 25, `${key}: ${first}, not ${began}`);
    await turn(guide);
    assert.deepEqual(await heading(), began);
  }
  // A line that the reader went to stays in view, also without scrolling.
  await turn(code);
  const last = number(began[0]) + 5;
  await goTo(4 * last + 1);
  await turn(guide);
  const [next] = await heading();
  assert.ok([last, last + 1].includes(number(next)), `${next}, not Part ${last}`);
  await turn(code);
  await scroll(code, (await top(code)) + 1200);
  const [further] = await headed();
  await turn(guide);
  const [reads] = await heading();
  assert.ok(number(reads) > last + 1, reads);
  assert.ok(Math.abs(number(reads) - number(further)) < 3, `${reads}, not ${further}`);
  const was = await heading();
  await press("Control+f");
  await shows("guide.md");
  // Nothing is said of a count before the search has ended.
  const searched = Promise.withResolvers();
  const late = (route) => searched.promise.then(() => route.continue());
  await page.route("**/owner/search", late);
  const searching = page.waitForRequest("**/owner/search");
  await page.getByLabel("Search in the file").fill("## Part 1");
  await searching;
  const counted = page.locator(".findBar [role=status]");
  assert.equal(await counted.textContent(), "");
  searched.resolve();
  await heard("0 of 11");
  await page.unroute("**/owner/search", late);
  await press("Escape");
  await guide.locator("h2").first().waitFor();
  await frames(page);
  assert.deepEqual(await heading(), was);
  // Whoever read on in the source gets the document there.
  await press("Control+f");
  await shows("guide.md");
  await frames(page);
  await scroll(code, (await top(code)) + 1200);
  const [read] = await headed();
  await press("Escape");
  await guide.locator("h2").first().waitFor();
  await frames(page);
  assert.ok(Math.abs(number((await heading())[0]) - number(read)) < 3, read);
  // The end of the source comes before the line at the top of the document's end.
  // Wrapped lines get their heights only once they are drawn.
  for (const wrap of [true, false]) {
    await open("use.ts");
    await press("y");
    await page.waitForFunction((wrap) => !!document.querySelector(".code.wrap") === wrap, wrap);
    for (const name of ["uneven.md", "list.md"]) {
      await open(name);
      await press("End");
      await frames(page);
      await press("Control+f");
      await shows(name);
      await frames(page);
      await press("Escape");
      await guide.locator("h2").first().waitFor();
      await frames(page);
      const left = await guide.evaluate((el) => el.scrollHeight - el.clientHeight - el.scrollTop);
      assert.ok(left < 2, `${name}: ${left} px above the end, wrapped: ${wrap}`);
    }
  }
  // The row above the first one comes later when the source is new. That is no move.
  await open("rule.md");
  await guide
    .locator("h2")
    .nth(40)
    .evaluate((el) => el.scrollIntoView());
  await frames(page);
  await scroll(guide, (await top(guide)) - 10);
  const [part40, high] = await heading();
  await press("m");
  await code.locator(".source").filter({ hasText: part40 }).waitFor();
  await code.locator('.row[aria-label*="line 160"]').waitFor();
  await frames(page);
  await press("m");
  await guide.locator("h2").first().waitFor();
  await frames(page);
  const [again, height] = await heading();
  assert.ok(again === part40 && Math.abs(height - high) < 2, `${again} at ${height}, not ${high}`);
  // Code that is taller than the pane goes on at the line that was at its top.
  await open("code.md");
  await press("End");
  await frames(page);
  const step = await guide.evaluate((el) => {
    const block = [...el.querySelectorAll("pre")].at(-1).getBoundingClientRect();
    return ((el.getBoundingClientRect().top - block.top) / block.height) * 80;
  });
  await press("m");
  await shows("code.md");
  await frames(page);
  const from = await code.evaluate((el) => {
    const { left, top } = el.getBoundingClientRect();
    const row = document.elementFromPoint(left + 300, top + 5).closest(".row");
    return Number(row.textContent.match(/step\((\d+)\)/)?.[1]);
  });
  assert.ok(step > 9 && Math.abs(from - step) < 4, `step ${from}, not ${step}`);
  // Inside a long list it goes on at the entry.
  await open("list.md");
  await press("End");
  await frames(page);
  await press("Control+f");
  await shows("list.md");
  await frames(page);
  await scroll(code, (await top(code)) - 300);
  const entry = (pane, rows) =>
    pane.evaluate((el, rows) => {
      const { top } = el.getBoundingClientRect();
      const seen = [...el.querySelectorAll(rows)].filter(
        (row) => row.getBoundingClientRect().top > top - 5 && /Entry \d/.test(row.textContent),
      );
      const first = Math.min(...seen.map((row) => Number(row.textContent.match(/Entry (\d+)/)[1])));
      return first;
    }, rows);
  const reached = await entry(code, ".row");
  assert.ok(reached > 9, `Entry ${reached}`);
  await press("Escape");
  await guide.locator("h2").first().waitFor();
  await frames(page);
  const shown = await entry(guide, "li");
  assert.ok(Math.abs(shown - reached) < 4, `Entry ${shown}, not ${reached}`);
  await open("guide.md");

  // After a jump, here to a line, the source stays.
  await press("Control+f");
  await shows("guide.md");
  await code.focus();
  await press("Control+g");
  await page.getByRole("dialog", { name: "Go to line" }).locator("input").fill("40");
  await press("Enter");
  await code.locator(".row.active").filter({ hasText: "40" }).waitFor();
  await press("Escape");
  await page.locator(".findBar").waitFor({ state: "detached" });
  await frames(page);
  assert.equal(await guide.count(), 0);

  // Commands say when nothing matches, close on the first Escape, and reload.
  const commands = page.getByLabel("Find a command");
  await press("?");
  await commands.fill("no such command");
  await page.getByText("No matching commands").waitFor();
  await press("Escape");
  await commands.waitFor({ state: "detached" });
  await open("other.ts");
  await scroll(code, 700);
  const address = page.url();
  renameSync(join(repo, "other.ts"), join(repo, "renamed.ts"));
  await page.getByText("Changed on disk").waitFor({ timeout: 15_000 });
  await press("?");
  await commands.fill("reload what");
  await press("Enter");
  await page.getByRole("button", { name: "Open renamed.ts" }).click();
  await at("renamed.ts", 700, "renamed");
  // The window was closed at a file that is gone since. It takes what is there.
  const [, exploration_id] = address.split("#explore=");
  const closed = JSON.stringify({ exploration_id, target: { path: "other.ts" } });
  await page.goto("about:blank");
  await page.goto(`${address}&place=${encodeURIComponent(closed)}`);
  await guide.getByText("Read this first").waitFor();
  await page.locator(".messages").getByText("other.ts is gone").waitFor();

  // A result of a search is marked in the version of the file that it was found in,
  // and not after a Reload or in a window that opens again.
  await open("use.ts");
  await press("Control+Shift+F");
  await page.getByLabel("Search in all files", { exact: true }).fill("work79();");
  await press("Enter");
  const marked = (text) =>
    page.waitForFunction(
      (text) => String([...(CSS.highlights.get("current-match") ?? [])]) === text,
      text,
    );
  await marked("work79();");
  await press("Escape");
  await press("Escape");
  const [result, place] = await page.evaluate(() => [location.href, JSON.stringify(history.state)]);
  assert.match(place, /"match"/);
  const lines = readFileSync(join(repo, "use.ts"), "utf8").trimEnd().split("\n");
  put("use.ts", ["// One.", "// Two.", ...lines]);
  const moved = code.locator('.row[data-row="4"]').filter({ hasText: "work79();" });
  await page.getByRole("button", { name: "Reload", exact: true }).click({ timeout: 15_000 });
  await moved.waitFor();
  await frames(page);
  await marked("");
  await page.goto("about:blank");
  await page.goto(`${result}&place=${encodeURIComponent(place)}`);
  await moved.waitFor();
  await frames(page);
  await marked("");

  // Back to an entry whose place another version of the app has saved.
  await page.evaluate(() => {
    const { entry: _, ...place } = history.state;
    const other = { ...place, entry: "other", target: { path: "use.ts" }, position: { row: 5 } };
    history.pushState(other, "", location.href);
    history.pushState({ ...place, entry: "last" }, "", location.href);
  });
  await page.goBack();
  await shows("use.ts");

  // A control that gets the focus while a file is on its way keeps it.
  const rows = "**/owner/file_rows";
  const arrives = Promise.withResolvers();
  const slow = (route) => arrives.promise.then(() => route.continue());
  await page.route(rows, slow);
  await routesApply(page);
  const wanted = page.waitForRequest(rows);
  await page.locator('.file[data-path="tall.ts"]').click();
  await wanted;
  await page.locator(".panelButton").focus();
  arrives.resolve();
  await shows("tall.ts");
  await frames(page);
  const kept = () => document.activeElement.matches(".panelButton");
  assert.ok(await page.evaluate(kept), "the code took the focus");
  await page.unroute(rows, slow);

  // Comment is for the line that a jump goes to, also before its rows are there.
  const landed = Promise.withResolvers();
  const jumps = (route) => landed.promise.then(() => route.continue());
  await page.route(rows, jumps);
  await routesApply(page);
  await code.focus();
  const end = page.waitForRequest(rows);
  await press("End");
  await end;
  await page.locator("footer button").filter({ hasText: "Comment" }).click();
  landed.resolve();
  await page.locator(".blurbTitle").filter({ hasText: "tall.ts · head line 3000" }).waitFor();
  await press("Escape");
  await page.unroute(rows, jumps);

  // The keys go line by line in close lines that wrap, whose letters are higher.
  await changeAndRead(page, { "viewer.line_spacing": 75 });
  await open("long.ts");
  await press("y");
  await page.locator(".code.wrap").waitFor();
  await goTo(279);
  await blank("function work69()");
  for (let i = 1; i <= 30; i++) {
    const was = await code.evaluate((el) => el.scrollTop);
    await press("ArrowUp");
    const row = code.locator(`.row.active[data-row="${278 - i}"]`);
    await row.waitFor();
    const [by, height] = await row.evaluate(
      (el, was) => [was - el.closest(".code").scrollTop, el.getBoundingClientRect().height],
      was,
    );
    assert.ok(by < height + 2, `to line ${279 - i} the code moved by ${by} px, not ${height}`);
  }
  await press("y");
  await changeAndRead(page, { "viewer.line_spacing": 100 });

  // A line opens at the start of its paragraph, not at a link in it.
  const submit = ["submit", "--json", "--input", "-"];
  const item = { path: "link.md", lines: [[81, 81]] };
  const review = JSON.parse(
    execFileSync(rvw, submit, {
      ...options,
      env: { ...env, RVW_SESSION: "places" },
      input: JSON.stringify({ repo, head: "HEAD", mode: "non_blocking", items: [item] }),
    }),
  );
  await page.goto(review.items[0].url);
  const paragraph = guide.locator("p").filter({ hasText: "the link" });
  await paragraph.waitFor();
  await frames(page);
  const [pane, start] = [await guide.boundingBox(), await paragraph.boundingBox()];
  assert.ok(start.y >= pane.y - 1, `The line starts ${pane.y - start.y} px above the pane`);
  execFileSync(rvw, ["withdraw", review.review_id], {
    ...options,
    env: { ...env, RVW_SESSION: "places" },
  });
}
