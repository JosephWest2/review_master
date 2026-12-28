import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { frames, point } from "./navigation.mjs";
import { routesApply, settles } from "./responses.mjs";

const parts = 400;
const line = (n) => 4 * n + 2;
// Four lines for each function: its comment, its head, its body and its end.
function source(name) {
  const lines = [];
  for (let i = 0; i < parts; i++)
    lines.push(
      `/** Adds ${i} in the ${name} file. */`,
      `export function add${i}(count: number) {`,
      `  return ${i ? `add${i - 1}(count)` : "count"} + ${i};`,
      "}",
    );
  return `${lines.join("\n")}\n`;
}

function fixture(root, env, rvw) {
  const repo = join(root, "peek");
  const options = {
    cwd: repo,
    env: { ...env, RVW_SESSION: "peek" },
    encoding: "utf8",
  };
  const git = (...args) => execFileSync("git", args, options);
  // The desktop and the browser each read a review of their own.
  if (!existsSync(repo)) {
    mkdirSync(repo);
    git("init", "-q", "-b", "main");
    // Not "head": where case does not count in file names, that is HEAD.
    for (const name of ["old", "new", "next"]) {
      const use = `import { add200 } from "./counts";\n// ${name}\nadd200(1);\n`;
      const counts = name === "next" ? "// Nothing here.\n" : source(name);
      writeFileSync(join(repo, "counts.ts"), counts);
      writeFileSync(join(repo, "use.ts"), use);
      git("add", ".");
      const who = ["-c", "user.name=Example", "-c", "user.email=test@example.invalid"];
      git(...who, "commit", "-qm", name);
      git("branch", name);
    }
  }
  return (op, body) => {
    const input = JSON.stringify(body);
    return JSON.parse(execFileSync(rvw, [op, "--json", "--input", "-"], { ...options, input }));
  };
}

// Peek leaves the line it was opened from in view, and gives the code its place
// back, unless the reader scrolled.
async function keptLine(page, press) {
  const code = page.locator(".code");
  await point(page, "add200(1)", "add200");
  await press("g");
  await page.locator('.code[aria-label="counts.ts"] .row.active').waitFor();
  const top = () => code.evaluate((el) => el.scrollTop);
  const row = code.locator(".row").filter({ hasText: "return add299(count)" });
  const below = () =>
    row.evaluate((el) => {
      const pane = el.closest(".code");
      const end = pane.getBoundingClientRect().top + pane.clientHeight;
      return el.getBoundingClientRect().bottom - end;
    });
  for (const scrolls of [false, true]) {
    await code.evaluate((el) => {
      const { height } = el.querySelector(".row").getBoundingClientRect();
      el.scrollTop = 1203 * height - el.clientHeight + 40;
    });
    await row.waitFor();
    const before = await top();
    assert.ok((await below()) <= 0);
    await point(page, "return add299(count)", "add299");
    await press("v");
    await page.locator(".peek .definition").waitFor();
    // A pixel for a scale that is no whole number.
    assert.ok((await below()) <= 1, `${await below()} px of the line are hidden`);
    assert.ok((await top()) > before);
    if (scrolls) await code.evaluate((el) => el.scrollBy(0, 30));
    const last = await top();
    await press("Escape");
    await page.locator(".peek").waitFor({ state: "detached" });
    assert.equal(await top(), scrolls ? last : before);
  }
  await page.goBack();
  await page.locator('.code[aria-label="use.ts"] .source').first().waitFor();
}

// Peek holds the whole of one side of a file, and names in it have cards.
export async function wholeFileInPeek(page, root, env, rvw) {
  const agent = fixture(root, env, rvw);
  const review = agent("submit", {
    repo: join(root, "peek"),
    head: "new",
    base: "old",
    title: "Whole file in Peek",
    mode: "non_blocking",
    items: [{ path: "use.ts" }],
  });
  const press = (key) => page.keyboard.press(key);
  const excerpt = page.locator(".peek .excerpt");
  const card = page.locator(".signature");
  // The lines in view, in the order of the page.
  const inView = () =>
    excerpt.evaluate((el) => {
      const pane = el.getBoundingClientRect();
      return Array.from(el.querySelectorAll("[data-line]"), (row) => [
        Number(row.dataset.line),
        row.querySelector("code").textContent,
        row.getBoundingClientRect(),
      ])
        .filter(([, , box]) => box.top >= pane.top && box.bottom <= pane.bottom)
        .map(([n, text]) => [n, text]);
    });
  const show = async (top, n) => {
    await excerpt.evaluate((el, top) => el.scrollTo(0, top), top);
    await excerpt.locator(`[data-line="${n}"]`).waitFor();
    await frames(page);
  };
  const box = async (n, name) =>
    excerpt.locator(`[data-line="${n}"] > code`).evaluate((code, name) => {
      const nodes = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
      while (nodes.nextNode() && !nodes.currentNode.data.includes(name));
      const range = document.createRange();
      const at = nodes.currentNode.data.indexOf(name);
      range.setStart(nodes.currentNode, at);
      range.setEnd(nodes.currentNode, at + name.length);
      const { left, right, top, bottom } = range.getBoundingClientRect();
      return { left, right, x: (left + right) / 2, y: (top + bottom) / 2 };
    }, name);
  await page.goto(review.items[0].url);
  await page.locator('.code[aria-label="use.ts"] .source').first().waitFor();
  const reader = () => page.locator(".code").evaluate((el) => el.scrollTop);
  const settled = settles(page, "/owner/file_rows");

  for (const [side, version] of [
    ["base", "old"],
    ["head", "new"],
  ]) {
    if (!(await page.locator(".code.split").count())) await press("s");
    await page.locator(".code.split").waitFor();
    await point(page, "add200(1)", "add200", side);
    await press("v");
    await excerpt.locator(".definition").waitFor();
    // It opens with the comment above the definition in view.
    const text = source(version).split("\n");
    const opened = await inView();
    const at = opened.findIndex(([n]) => n === line(200));
    assert.ok(at > 0 && at < opened.length - 3, JSON.stringify(opened));
    assert.equal(await excerpt.locator(".definition").getAttribute("data-line"), `${line(200)}`);
    const before = await reader();
    for (const [top, n] of [
      [0, 1],
      [1e9, 4 * parts],
      [100 * 20, 100],
    ]) {
      await show(top, n);
      const seen = await inView();
      assert.ok(seen.length > 2);
      for (const [n, code] of seen) assert.equal(code, text[n - 1], `${side} ${n}`);
      assert.ok((await excerpt.locator("[data-line]").count()) < 100);
    }
    assert.equal(await reader(), before);

    // Cards far from the definition. Once there is one, the pointer asks for
    // nothing more.
    await show(1e9, 4 * parts);
    const asked = [];
    // The stream of events begins again by itself. The report for agents of what
    // is pointed at is still that of `add200`: it waits until nothing has moved
    // or scrolled for 100 ms, which can be between two of these steps.
    const note = (request) => {
      if (!/\/owner\/(events|viewer_state)$/.test(request.url())) asked.push(request.url());
    };
    let name;
    for (const n of [1, 2]) {
      name = await box(4 * (parts - n) + 3, `add${parts - n - 1}`);
      await page.mouse.move(name.left + 2, name.y);
      await page.mouse.move(name.x, name.y);
      await card.filter({ hasText: `Adds ${parts - n - 1} in the ${version} file.` }).waitFor();
      // Rows can still be on their way after the scrolling.
      await settled();
      if (n === 1) page.on("request", note);
    }
    page.off("request", note);
    assert.deepEqual(asked, []);
    // Beside the names there is none, whatever the reader has behind Peek.
    await page.mouse.move(name.right + 300, name.y);
    await card.waitFor({ state: "detached" });
    await press("Escape");
    await page.locator(".peek").waitFor({ state: "detached" });
  }

  await keptLine(page, press);

  // A new revision leaves an open Peek on the file it was opened in.
  await point(page, "add200(1)", "add200");
  await press("v");
  await excerpt.locator(".definition").waitFor();
  agent("revise", { review_id: review.review_id, head: "next" });
  await page.getByText("Revision 2").first().waitFor();
  await show(0, 1);
  assert.equal((await inView())[0][1], "/** Adds 0 in the new file. */");

  // A selection keeps its start when that is scrolled away, and is copied and
  // commented on whole.
  await page.evaluate(() => {
    navigator.clipboard.write = async ([item]) => {
      window.copied = await (await item.getType("text/plain")).text();
    };
  });
  const from = await box(2, "add0");
  await page.mouse.move(from.left + 1, from.y);
  await page.mouse.down();
  await page.mouse.move(from.right - 1, from.y, { steps: 3 });
  await page.mouse.up();
  await show(1e9, 4 * parts);
  const to = await box(4 * parts - 2, "count");
  await page.keyboard.down("Shift");
  await page.mouse.click(to.right - 1, to.y);
  await page.keyboard.up("Shift");
  assert.ok((await excerpt.locator("[data-line]").count()) < 100);
  await press("ControlOrMeta+c");
  await page.waitForFunction(() => window.copied);
  const all = source("new");
  const end = all.indexOf("count", all.indexOf(`add${parts - 1}(`)) + "count".length;
  assert.equal(await page.evaluate(() => window.copied), all.slice(all.indexOf("add0"), end));
  await press("c");
  const title = page.locator(".blurbTitle b");
  await title.getByText(`counts.ts · head lines 2–${4 * parts - 2}`).waitFor();
  await press("Escape");
  // A drag that leaves Peek ends with the last line in view, not beyond it, and
  // upwards with the first one.
  await show(100 * 20, 100);
  const start = await box(102, "add25");
  for (const [out, edge] of [
    [(await page.locator("footer").boundingBox()).y + 8, -1],
    [(await page.locator(".peek").boundingBox()).y - 8, 0],
  ]) {
    await page.evaluate(() => getSelection().removeAllRanges());
    await page.mouse.move(start.left + 1, start.y);
    await page.mouse.down();
    await page.mouse.move(start.x, out, { steps: 4 });
    await page.mouse.up();
    const last = await page.evaluate(
      () => getSelection().focusNode.parentElement.closest("[data-line]").dataset.line,
    );
    const seen = (await inView()).at(edge)[0];
    assert.ok(Math.abs(last - seen) <= 1, `${last} instead of ${seen}`);
  }
  // One that starts in the heading starts with the first line that was in view.
  // Peek scrolls while the pointer is at its edge, so here the drag ends above
  // the lines that were in view at first. A later scroll changes nothing, and a
  // comment is on the same lines.
  await show(101 * 20, 102);
  const pane = await excerpt.boundingBox();
  const old = (await inView())[0][0];
  await page.mouse.move(start.x, pane.y - 2);
  await page.mouse.down();
  await page.mouse.move(start.x, pane.y + 6, { steps: 4 });
  await page.waitForFunction(
    (top) => document.querySelector(".peek .excerpt").scrollTop < top,
    (101 - 8) * 20,
  );
  await page.mouse.move(start.x, pane.y + 50);
  await page.mouse.up();
  // The browser can end it in the text or, at the start of a line, in its row.
  const until = await page.evaluate(() => {
    const { focusNode } = getSelection();
    const at = focusNode instanceof Element ? focusNode : focusNode.parentElement;
    return Number(at.closest("[data-line]")?.dataset.line);
  });
  const top = (await inView())[0][0];
  assert.ok(top <= until && until < old, `${until} is not between ${top} and ${old}`);
  let taken;
  for (const at of [101 * 20, 1e9]) {
    await show(at, at === 1e9 ? 4 * parts : 102);
    await page.evaluate(() => {
      window.copied = undefined;
    });
    await press("ControlOrMeta+c");
    await page.waitForFunction(() => window.copied);
    const text = await page.evaluate(() => window.copied);
    taken ??= text;
    assert.equal(text, taken);
  }
  const began = until + 1 - taken.split("\n").length;
  const ended = taken.endsWith("\n") ? until - 1 : until;
  assert.ok(began === top || began === top - 1, `${began} instead of ${top}`);
  await press("f");
  await page.getByText("To find what is marked").waitFor();
  await press("c");
  await title.getByText(`counts.ts · head lines ${began}–${ended}`).waitFor();
  await press("Escape");
  // Two or three clicks mark a brace, or its line, without the number. `f` takes
  // the name under the pointer.
  const mark = async (n, name, clickCount) => {
    await show(1e9, 4 * parts);
    const { left, y } = await box(n, name);
    await page.mouse.click(left + 2, y, { clickCount });
    return page.evaluate(() => String(getSelection()));
  };
  assert.equal(await mark(4 * parts, "}", 2), "}");
  assert.equal(await mark(4 * parts, "}", 3), "}");
  await mark(4 * parts - 1, `add${parts - 2}`, 3);
  await press("f");
  const field = page.getByLabel("Search in the file", { exact: true });
  await field.waitFor();
  assert.equal(await field.inputValue(), `add${parts - 2}`);
  await press("Escape");
  // A drag over all of a line is a text to find, also when its end is under the
  // notice from above, as it is in a small window.
  const last = excerpt.locator(`[data-line="${4 * parts - 2}"] > code`);
  const { x, y, width, height } = await last.evaluate((el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    return range.getBoundingClientRect().toJSON();
  });
  const notice = page.locator(".messages > div").filter({ hasText: "To find what is marked" });
  await notice.evaluate(
    (el, [left, top]) => {
      Object.assign(el.style, {
        position: "fixed",
        left: `${left}px`,
        top: `${top}px`,
      });
    },
    [x + width - 20, y - 10],
  );
  await page.mouse.move(x + 1, y + height / 2);
  await page.mouse.down();
  await page.mouse.move(x + width - 1, y + height / 2, { steps: 4 });
  const dragged = await last.textContent();
  assert.equal(await page.evaluate(() => String(getSelection())), dragged);
  await page.mouse.up();
  await press("f");
  await field.waitFor();
  assert.equal(await field.inputValue(), dragged);
  await press("Escape");
  // It can still be pressed.
  await notice.getByRole("button").click();
  await notice.waitFor({ state: "detached" });
  // Select all takes the page, and stays when a key comes.
  await page.evaluate(() => document.execCommand("selectAll"));
  await page.locator(".peek .locationHeader").click({ button: "right" });
  await press("ControlOrMeta+c");
  assert.match(await page.evaluate(() => String(getSelection())), /Open definition/);
  await page.evaluate(() => getSelection().removeAllRanges());

  // With no room beside the name, its card leaves all of Peek in view.
  await excerpt.evaluate((el) => {
    el.style.width = "24rem";
  });
  await show(1e9, 4 * parts);
  const named = await box(4 * parts - 1, `add${parts - 2}`);
  await page.mouse.move(named.x - 2, named.y);
  await page.mouse.move(named.x, named.y);
  await card.waitFor();
  await frames(page);
  const [shown, whole] = [await card.boundingBox(), await page.locator(".peek").boundingBox()];
  assert.ok(shown.y + shown.height <= whole.y, JSON.stringify({ shown, whole }));
  await excerpt.evaluate((el) => el.scrollBy(0, -40));
  await card.waitFor({ state: "detached" });
  // Larger text keeps the first line in view, and a larger pane is filled.
  await show(100 * 20, 100);
  const [[kept]] = await inView();
  await page.evaluate(() => {
    document.documentElement.style.setProperty("--code-size", "1.3rem");
    document.dispatchEvent(new Event("rvw-font"));
  });
  await frames(page);
  const [[now]] = await inView();
  assert.ok(Math.abs(now - kept) <= 1, `${now} instead of ${kept}`);
  await excerpt.evaluate((el) => {
    el.style.maxHeight = el.parentElement.style.maxHeight = "80rem";
  });
  await excerpt.locator(`[data-line="${kept + 35}"]`).waitFor();
  await press("Escape");

  // Rows that failed to load come once the daemon answers, with one message.
  await page.reload();
  await page.locator('.code[aria-label="use.ts"] .source').first().waitFor();
  await point(page, "add200(1)", "add200");
  await press("v");
  await excerpt.locator(".definition").waitFor();
  const rows = "**/owner/file_rows";
  let failed = 0;
  await page.route(rows, (route) => {
    failed++;
    return route.fulfill({ status: 503, body: "{}" });
  });
  await routesApply(page);
  await excerpt.evaluate((el) => el.scrollTo(0, 0));
  const message = page.locator(".messages").getByText("Cannot complete file_rows (503)");
  await message.waitFor();
  while (failed < 3) await frames(page);
  assert.equal(await message.count(), 1);
  await page.unroute(rows);
  await excerpt.locator('[data-line="1"]').waitFor();
  await message.waitFor({ state: "detached" });
  await excerpt.focus();
  await press("Escape");
  await page.waitForFunction(() => document.activeElement.matches(".code"));
  agent("withdraw", { review_id: review.review_id });
}
