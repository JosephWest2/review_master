import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { change } from "./installation.mjs";
import { frames, moveToName, point } from "./navigation.mjs";
import { editorReady, news, routesApply, settles } from "./responses.mjs";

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
  const repo = join(root, "second");
  const options = {
    cwd: repo,
    env: { ...env, RVW_SESSION: "second" },
    encoding: "utf8",
  };
  const git = (...args) => execFileSync("git", args, options);
  // The desktop and the browser each read a review of their own.
  if (!existsSync(repo)) {
    mkdirSync(repo);
    git("init", "-q", "-b", "main");
    // Not "head": where case does not count in file names, that is HEAD.
    for (const name of ["old", "new", "next", "gone"]) {
      const use = `import { add200 } from "./counts";\n// ${name}\nadd200(1);\n`;
      const file = join(repo, "counts.ts");
      // The next one has ten lines more above the same functions.
      const more = name === "next" ? "// More.\n".repeat(10) : "";
      if (name === "gone") rmSync(file);
      else writeFileSync(file, more + source(name === "next" ? "new" : name));
      writeFileSync(join(repo, "use.ts"), use);
      writeFileSync(join(repo, "guide.md"), "A paragraph.\n\n".repeat(200));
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

const card = (page) => page.locator(".signature");
const main = (page) => page.locator("#source");
const second = (page) => page.locator(".secondPane");
const top = (code) => code.evaluate((el) => el.scrollTop);
const gone = (at) => at.waitFor({ state: "detached" });
const rowAt = (scope, text) => scope.locator(".row").filter({ hasText: text }).first();
const y = async (scope, text) => (await rowAt(scope, text).boundingBox()).y;

// The definition of add200 opens beside the use of it.
async function open(page, url, side = "head") {
  await page.goto(url);
  await page.locator('#source[aria-label="use.ts"] .source').first().waitFor();
  if (side === "base") await page.keyboard.press("s");
  await point(page, "add200(1)", "add200", side);
  await page.keyboard.press("v");
  await second(page).locator(".currentRange").filter({ hasText: "function add200" }).waitFor();
}

// One side of a file, all of it, with the same cards as in the main pane.
async function oneSide(page, url) {
  const code = second(page).locator(".code");
  const settled = settles(page, "/owner/file_rows");
  for (const [side, version] of [
    ["base", "old"],
    ["head", "new"],
  ]) {
    await open(page, url, side);
    assert.equal(await second(page).getAttribute("data-side"), side);
    const before = await top(main(page));
    const text = source(version).split("\n");
    await code.evaluate((el) => el.scrollTo(0, 1e9));
    await rowAt(code, `return add${parts - 2}(count)`).waitFor();
    await settled();
    const rows = await code
      .locator(".row")
      .evaluateAll((rows) =>
        rows.map((row) => [
          row.querySelectorAll(".number").length,
          Number(row.querySelector(".number").textContent),
          row.querySelector(".source").textContent,
        ]),
      );
    assert.ok(rows.length > 5 && rows.length < 100);
    for (const [numbers, n, line] of rows) assert.deepEqual([numbers, line], [1, text[n - 1]]);
    assert.equal(await top(main(page)), before);

    // Once there is a card, the pointer asks for nothing more.
    const asked = [];
    const note = (request) => {
      if (!/\/owner\/(events|viewer_state|explore)$/.test(request.url())) asked.push(request.url());
    };
    for (const n of [1, 2]) {
      await point(page, `return add${parts - n - 1}(count)`, `add${parts - n - 1}`, side, code);
      await card(page)
        .filter({ hasText: `Adds ${parts - n - 1} in the ${version} file.` })
        .waitFor();
      if (n === 1) page.on("request", note);
    }
    page.off("request", note);
    assert.deepEqual(asked, []);
  }
}

// v fills the second pane and g the main one, wherever the name is. What the main
// one does leaves the second alone.
async function twoPlaces(page, url) {
  const press = (key) => page.keyboard.press(key);
  const code = second(page).locator(".code");
  await open(page, url);
  await code.evaluate((el) => el.scrollBy(0, 30));
  const at = await top(code);
  const stays = async (what) => {
    await frames(page);
    assert.equal(await top(code), at, `${what} moved the second pane`);
    await rowAt(code, "function add200").waitFor();
  };
  const active = (text) => page.locator("#source .row.active").filter({ hasText: text }).waitFor();
  await point(page, "add200(1)", "add200");
  await press("g");
  await active("function add200");
  await stays("Go to definition");
  await point(page, "return add199(count)", "add199", "head", code);
  await press("g");
  await active("function add199");
  await stays("g in it");
  // The arrow keys are for the pane that g went to, until the pointer moves.
  await press("ArrowDown");
  await active("return add198(count)");
  await stays("An arrow key");
  await press("Control+f");
  await page.getByLabel("Search in the file", { exact: true }).fill("add300");
  await press("Enter");
  await active("add300");
  await press("Escape");
  await stays("Find");
  await press("Control+p");
  await page.getByRole("combobox", { name: "Find a file" }).fill("use.ts");
  await press("Enter");
  await page.locator('#source[aria-label="use.ts"] .source').first().waitFor();
  await stays("Another file");
  await press("Alt+ArrowLeft");
  await page.locator('#source[aria-label="counts.ts"] .source').first().waitFor();
  await stays("Back");
  for (const wraps of [1, 0]) {
    await press("y");
    await second(page)
      .locator(`.code${wraps ? ".wrap" : ":not(.wrap)"} .row`)
      .first()
      .waitFor();
    await stays("Wrapping the lines");
  }

  // It has a history of its own, for the same keys with the pointer over it.
  const address = page.url();
  const before = await top(main(page));
  await point(page, "return add199(count)", "add199", "head", code);
  await press("v");
  await code.locator(".currentRange").filter({ hasText: "function add199" }).waitFor();
  await press("ArrowDown");
  await code.locator(".row.active").filter({ hasText: "return add198(count)" }).waitFor();
  await press("Alt+ArrowLeft");
  await code.locator(".currentRange").filter({ hasText: "function add200" }).waitFor();
  await stays("Forward and back again");
  await press("Alt+ArrowRight");
  await code.locator(".currentRange").filter({ hasText: "function add199" }).waitFor();
  assert.equal(page.url(), address);
  assert.equal(await top(main(page)), before);

  // The keys close a list in it first. A reload of the page keeps the pane.
  await point(page, "return add198(count)", "add198", "head", code);
  await press("w");
  const list = second(page).locator(".navigationResults");
  await list.locator(".results button").first().waitFor();
  const arrow = await list.getAttribute("data-arrow");
  assert.ok(arrow, "the list is not at its name");
  await press("Escape");
  await gone(list);
  await page.reload();
  await code.locator(".currentRange").filter({ hasText: "function add199" }).waitFor();
  await press("q");
  await gone(second(page));
}

// The line that is read keeps its height, or stays in view if the pane takes its room.
async function sameHeight(page, url) {
  const press = (key) => page.keyboard.press(key);
  const code = main(page);
  const pane = second(page);
  await change(page, "viewer.second_pane", "right");
  await open(page, url);
  await press("q");
  await gone(pane);
  await point(page, "add200(1)", "add200");
  await press("g");
  await page.locator('#source[aria-label="counts.ts"] .row.active').waitFor();
  for (const wrap of [false, true]) {
    if (wrap) {
      // So narrow that each of the lines above wraps in half of the window.
      await page.evaluate(() => document.documentElement.style.setProperty("--code-size", "2rem"));
      await page.evaluate(() => document.dispatchEvent(new Event("rvw-font")));
      await press("y");
      await page.locator("#source.wrap .row").first().waitFor();
    }
    // The lower one just shows in full. With more rows the edge below would cut it.
    for (const low of [false, true]) {
      const text = "return add249(count) + 250";
      await code.evaluate((el) => el.scrollTo(0, 0));
      await press("Control+g");
      await page.getByLabel("Line number").fill(String(line(250) + 1));
      await press("Enter");
      await rowAt(code, text).waitFor();
      await frames(page);
      const box = await code.boundingBox();
      const row = await rowAt(code, text).boundingBox();
      const down = low ? box.height - 1.5 * row.height : 0.4 * box.height;
      await code.evaluate((el, by) => el.scrollBy(0, by), row.y - box.y - down);
      await frames(page);
      const name = await moveToName(page, text, "add249", "head");
      const first = await y(code, text);
      const kept = async (what) => {
        await frames(page);
        const now = await rowAt(code, text).boundingBox();
        const { y: from, height } = await code.boundingBox();
        const room = from + height - now.height;
        const wanted = Math.max(from, Math.min(first, room));
        assert.ok(
          Math.abs(now.y - wanted) <= 1.5,
          `${what} moved the line from ${first} to ${now.y}, not ${wanted}: ${JSON.stringify({ wrap, low })}`,
        );
      };
      assert.ok(name);
      await press("v");
      await pane.locator(".currentRange").filter({ hasText: "function add249" }).waitFor();
      await kept("Opening");
      for (const place of ["bottom", "right"]) {
        await press("Shift+V");
        await page.locator(`.panes[data-place=${place}]`).waitFor();
        await kept(`Moving to the ${place}`);
        // Its border drags in real time, and each place has a size of its own.
        const edge = page.getByRole("separator", { name: /Second pane/ });
        const { x, y: up, width, height } = await edge.boundingBox();
        const [cx, cy] = [x + width / 2, up + height / 2];
        const size = async () => (await pane.boundingBox())[place === "right" ? "width" : "height"];
        const before = await size();
        await page.mouse.move(cx, cy);
        await page.mouse.down();
        await page.mouse.move(cx + 60, cy + 60, { steps: 4 });
        await frames(page);
        const moved = before - (await size());
        // A low window ends a drag below at the least height, which holds against any greatest.
        const least = await pane.evaluate((el) => {
          el.style.maxHeight = "0";
          const { height } = el.getBoundingClientRect();
          el.style.maxHeight = "";
          return height;
        });
        const wanted = place === "right" ? 60 : Math.min(60, before - least);
        assert.ok(
          wanted > 20 && Math.abs(moved - wanted) <= 2,
          `the border moved by ${moved}, not ${wanted}: ${JSON.stringify({ place, before, least })}`,
        );
        await kept("Dragging");
        await press("Escape");
        await page.mouse.up();
        assert.ok(await pane.isVisible());
      }
      await press("q");
      await gone(pane);
      await frames(page);
      const last = await y(code, text);
      const seen = JSON.stringify({ first, last, wrap, low });
      assert.ok(Math.abs(last - first) <= 1.5, `Closing moved the line: ${seen}`);
      if (wrap) continue;
      // A scroll as the pane goes, before the code is drawn at its new size, stays.
      for (const by of [130, -130]) {
        await press("v");
        await pane.locator(".currentRange").filter({ hasText: "function add249" }).waitFor();
        await frames(page);
        await page.evaluate((by) => {
          window.scrolled = new Promise((done) => {
            const code = document.querySelector("#source");
            const closed = new MutationObserver(() => {
              if (document.querySelector(".secondPane")) return;
              closed.disconnect();
              code.scrollTop += by;
              done(code.scrollTop);
            });
            closed.observe(document.querySelector(".panes"), { childList: true });
          });
        }, by);
        await press("q");
        const to = await page.evaluate(() => window.scrolled);
        await frames(page);
        await frames(page);
        const now = await code.evaluate((el) => el.scrollTop);
        assert.ok(Math.abs(now - to) <= 1.5, `Closing undid a scroll of ${by}: ${now}, not ${to}`);
        await code.evaluate((el, by) => el.scrollBy(0, -by), by);
        await frames(page);
      }
    }
  }
  await press("y");
  await page.evaluate(() => document.documentElement.style.removeProperty("--code-size"));
  await page.evaluate(() => document.dispatchEvent(new Event("rvw-font")));
  await change(page, "viewer.second_pane", "auto");
}

// What acts on a line knows which pane it is in.
async function keysForLines(page, url) {
  const press = (key) => page.keyboard.press(key);
  const code = second(page).locator(".code");
  await open(page, url);
  await page.evaluate(() => {
    navigator.clipboard.write = async ([item]) => {
      window.copied = await (await item.getType("text/plain")).text();
    };
  });
  const editor = "**/owner/open_editor";
  await page.route(editor, (route) => route.fulfill({ body: "" }));
  await routesApply(page);
  await editorReady(page);
  const title = page.locator(".blurbTitle b");
  const targets = async () => {
    await press("c");
    const comment = await title.textContent();
    await press("Escape");
    await gone(page.locator(".blurb"));
    await page.evaluate(() => {
      window.copied = undefined;
    });
    await press("l");
    await page.waitForFunction(() => window.copied);
    const copied = await page.evaluate(() => window.copied);
    const edited = page.waitForRequest(editor);
    await press("o");
    const { path, line } = (await edited).postDataJSON();
    return [comment, /\w+\.ts:[\d-]+/.exec(copied)[0], `${path}:${line}`];
  };
  const all = (path, line) => [`${path} · head line ${line}`, `${path}:${line}`, `${path}:${line}`];
  // The pane opened, and the pointer is still where it was.
  assert.deepEqual(await targets(), all("use.ts", 3));
  await point(page, "return add199(count)", "add199", "head", code);
  assert.deepEqual(await targets(), all("counts.ts", line(200) + 1));
  // Marked text counts wherever the pointer is, and one pane has it at a time.
  const { x, y: at } = await rowAt(code, "return add199(count)").locator(".ink").boundingBox();
  await page.mouse.move(x + 30, at + 8);
  await page.mouse.down();
  await page.mouse.move(x + 60, at + 28, { steps: 4 });
  await page.mouse.up();
  await moveToName(page, "add200(1)", "add200", "head");
  await press("c");
  await title.getByText(`counts.ts · head lines ${line(200) + 1}–${line(200) + 2}`).waitFor();
  // The box is about the second pane, which gets the keys back and marks the draft.
  await page.keyboard.type("Why so?");
  await press("Escape");
  await code.locator(".marker.draft").waitFor();
  assert.ok(await code.evaluate((el) => el === document.activeElement));
  await page.mouse.dblclick(...(await moveToName(page, "add200(1)", "add200", "head")));
  await point(page, "function add200", "add200", "head", code);
  await press("c");
  await title.getByText("use.ts · head line 3").waitFor();
  await press("Escape");
  await code.locator(".marker.draft").click();
  await page.locator(".blurb textarea").fill("");
  await press("Escape");
  await gone(code.locator(".marker.draft"));
  await page.unroute(editor);
}

// The Comment button takes the line that the footer names, in the pane that was last
// clicked, scrolled or read with the keys. Its keys go by the wheel as well.
async function paneInUse(page, url) {
  const press = (key) => page.keyboard.press(key);
  const code = second(page).locator(".code");
  const footer = page.locator("footer");
  const title = page.locator(".blurbTitle b");
  const button = footer.getByRole("button", { name: "Comment", exact: true });
  const box = async (named) => {
    await title.getByText(named).waitFor();
    await press("Escape");
    await gone(page.locator(".blurb"));
  };
  await open(page, url);
  // The pointer crosses other code on its way to the button.
  const comments = async (file, named) => {
    await footer.getByText(named).waitFor();
    const { x, y, width, height } = await button.boundingBox();
    await page.mouse.move(x + width / 2, y + height / 2, { steps: 15 });
    const [line] = (await footer.textContent()).match(/(head|base) line \d+/);
    await page.mouse.down();
    await page.mouse.up();
    await box(new RegExp(`${file} · ${line.replace("line", "lines?")}\\b`));
  };
  const read = ["return add199(count)", "add199", "head", code];
  const there = `second pane · typescript · head line ${line(200) + 1}`;
  await page.mouse.click(...(await point(page, ...read)));
  await comments("counts.ts", there);
  // Reading on in the main pane, where nothing scrolls.
  await point(page, "add200(1)", "add200");
  await press("ArrowDown");
  await comments("use.ts", /^(?!.*second pane).* line \d/);
  await page.mouse.click(...(await moveToName(page, "// new", "new", "head")));
  await comments("use.ts", "typescript · head line 2 ");
  // Marked with the keys, it is the first line of what is marked. A click beside the
  // text marks no name before that.
  const [x, y] = await moveToName(page, "// new", "new", "head");
  await page.mouse.click(x + 200, y);
  await press("Shift+ArrowDown");
  assert.match(await footer.textContent(), /head line 2 /);
  await comments("use.ts", "typescript · head line 2 ");
  await page.mouse.move(x + 200, y);
  await press("Control+a");
  assert.match(await footer.textContent(), /head line 1 /);
  await comments("use.ts", "typescript · head line 1 ");

  // The pointer rests over the second pane, and after a jump the keys are for the main one.
  await point(page, ...read);
  await press("Control+g");
  await page.getByLabel("Line number").fill("3");
  await press("Enter");
  await footer.getByText("typescript · head line 3 ").waitFor();
  await code.evaluate((el) => el.scrollBy(0, 5));
  await frames(page);
  await press("c");
  await box(/^use\.ts/);
  await page.mouse.wheel(0, 5);
  await footer.getByText("second pane").waitFor();
  await press("c");
  await box(/^counts\.ts/);
  // A flick over it that is still running after a jump does not take the keys back.
  const start = await page.evaluate(() => performance.now() + 1000);
  const turn = (...times) =>
    code.evaluate(
      (el, times) => {
        for (const value of times) {
          const event = new WheelEvent("wheel", { deltaY: 5, bubbles: true });
          el.dispatchEvent(Object.defineProperty(event, "timeStamp", { value }));
        }
      },
      times.map((ms) => start + ms),
    );
  await turn(0, 16);
  await press("Control+g");
  await page.getByLabel("Line number").fill("2");
  await press("Enter");
  await footer.getByText("typescript · head line 2 ").waitFor();
  await turn(150, 300, 450);
  await press("c");
  await box(/^use\.ts/);
  await turn(1000);
  await press("c");
  await box(/^counts\.ts/);
  await press("q");
  await gone(second(page));
}

// Beside a rendered document the keys are for the pane under the pointer as well,
// whichever has the focus.
async function documentKeys(page, url) {
  const press = (key) => page.keyboard.press(key);
  const pane = second(page);
  const code = pane.locator(".code");
  await open(page, url);
  await press("Control+p");
  await page.getByRole("combobox", { name: "Find a file" }).fill("guide.md");
  await press("Enter");
  const doc = page.locator(".document");
  await doc.locator("p").first().waitFor();
  await code.locator(".currentRange").filter({ hasText: "function add200" }).waitFor();
  const tops = async () => {
    await frames(page);
    // Over code a key can move only the line.
    const line = (el) => `${el.querySelector(".row.active")?.id} at ${el.scrollTop}`;
    return [await top(doc), await code.evaluate(line)];
  };
  await code.click();
  for (const over of ["document", "second pane"]) {
    const [moves, stays] = over === "document" ? [0, 1] : [1, 0];
    // A button of the pane, which has the focus once it was clicked.
    if (moves) await pane.getByRole("button", { name: "Close" }).focus();
    await (moves ? code : doc).hover();
    for (const key of ["End", "Home", "PageDown", "ArrowDown"]) {
      const before = await tops();
      await press(key);
      const after = await tops();
      assert.notEqual(after[moves], before[moves], `${key} over the ${over}`);
      assert.equal(after[stays], before[stays], `${key} over the ${over} moved the other one`);
    }
  }
  await press("q");
  await gone(pane);
}

// It reads the version that the main pane reads, finds its line again there, and
// says what became of the file.
async function versions(page, url, revise, show) {
  const code = second(page).locator(".code");
  await open(page, url);
  if (show) {
    show("use.ts", 1, "import");
    await page.locator(".agentBanner").waitFor();
    await page.locator("#source .row.active").filter({ hasText: "import" }).waitFor();
    await second(page).locator(".currentRange").filter({ hasText: "function add200" }).waitFor();
  }
  const height = async () => (await y(code, "function add200")) - (await code.boundingBox()).y;
  const before = await height();
  revise("next");
  await news(page).click();
  await second(page).getByText("Changed since you opened it").waitFor();
  const moved = rowAt(code, "function add200");
  await moved.waitFor();
  assert.equal(await moved.locator(".number").textContent(), String(line(200) + 10));
  assert.ok(Math.abs((await height()) - before) < 2);
  revise("gone");
  await news(page).click();
  await second(page).getByText("This file is not in this version").waitFor();
  await page.goBack();
  await moved.waitFor();
  await page.keyboard.press("q");
  await gone(second(page));
}

// Draws the code as soon as the pane is moved, before anything hears of its new size.
const drawFirst = (page) =>
  page.evaluate(() => {
    const draw = () => {
      for (const code of document.querySelectorAll(".panes .code"))
        code.dispatchEvent(new Event("scroll"));
    };
    new MutationObserver(draw).observe(document.querySelector(".panes"), {
      attributeFilter: ["data-place"],
    });
  });

// However often the pane goes there and back, each line in view of both panes ends
// where it was, also when no line was clicked.
async function thereAndBack(page, url) {
  const size = page.viewportSize();
  await page.setViewportSize({ width: 1920, height: 900 });
  await change(page, "viewer.second_pane", "right");
  await open(page, url);
  // So large that the lines fit below, and not in half of the window.
  await page.evaluate(() => document.documentElement.style.setProperty("--code-size", "3rem"));
  await page.evaluate(() => document.dispatchEvent(new Event("rvw-font")));
  await second(page).getByRole("button", { name: "Open in main pane" }).click();
  await page.locator('#source[aria-label="counts.ts"] .row.active').waitFor();
  await drawFirst(page);
  const tops = () =>
    page.locator(".panes .code").evaluateAll((panes) =>
      panes.map((pane) => {
        const { top, bottom } = pane.getBoundingClientRect();
        return [...pane.querySelectorAll(".row")].map((row) => {
          const y = row.getBoundingClientRect().top;
          return { text: row.textContent, y, seen: y >= top && y < bottom };
        });
      }),
    );
  for (const wrap of [false, true]) {
    if (wrap) await page.keyboard.press("y");
    await page
      .locator(`.panes .code${wrap ? ".wrap" : ":not(.wrap)"}`)
      .nth(1)
      .waitFor();
    for (const down of [464, 512, 548]) {
      await main(page).evaluate((el, by) => el.scrollBy(0, by), 300);
      await page.mouse.move(420, down);
      await frames(page);
      const before = await tops();
      for (let round = 0; round < 3; round++)
        for (const place of ["bottom", "right"]) {
          await page.keyboard.press("Shift+V");
          await page.locator(`.panes[data-place=${place}]`).waitFor();
          await frames(page);
        }
      const now = await tops();
      for (const [pane, lines] of before.entries())
        for (const { text, y } of lines.filter((line) => line.seen)) {
          const to = now[pane].find((line) => line.text === text)?.y;
          const where = JSON.stringify({ wrap, down, pane, text });
          assert.ok(Math.abs(to - y) < 5, `a line went from ${y} to ${to}: ${where}`);
        }
    }
  }
  await page.keyboard.press("y");
  await page.evaluate(() => document.documentElement.style.removeProperty("--code-size"));
  await page.evaluate(() => document.dispatchEvent(new Event("rvw-font")));
  await change(page, "viewer.second_pane", "auto");
  await page.setViewportSize(size);
  await page.keyboard.press("q");
  await gone(second(page));
}

// The line that it was opened for, or the one that is read in it, moves with it, and
// each button of its bar can be reached.
async function moves(page, url) {
  const size = page.viewportSize();
  const code = second(page).locator(".code");
  const at = (place) => page.locator(`.panes[data-place=${place}]`).waitFor();
  for (const read of ["opened", "wrapped", "clicked"]) {
    await page.setViewportSize({ width: 1920, height: 900 });
    await open(page, url);
    await at("right");
    let text = "function add200";
    if (read === "wrapped") {
      await page.keyboard.press("y");
      await second(page).locator(".code.wrap .row").first().waitFor();
    }
    if (read === "clicked") {
      text = "function add202";
      await page.mouse.click(...(await point(page, text, "add202", "head", code)));
    }
    // How far down the line is, as a share of the pane.
    const share = async () => {
      await frames(page);
      const box = await code.boundingBox();
      return ((await y(code, text)) - box.y) / box.height;
    };
    const first = await share();
    assert.ok(first > 0.2 && first < 0.6, `${read}: the line is at ${first} of the pane`);
    const kept = async (place, how) => {
      await at(place);
      let now = await share();
      // In a narrow window the bars above and long lines wrap in steps of their own.
      for (const start = Date.now(); Math.abs(now - first) >= 0.1; now = await share())
        if (Date.now() - start > 5000) break;
      assert.ok(Math.abs(now - first) < 0.1, `${read}: ${how} moved it from ${first} to ${now}`);
    };
    await page.keyboard.press("Shift+V");
    await kept("bottom", "The key");
    await second(page).getByRole("button", { name: "Move right" }).click();
    await kept("right", "The button");
    await change(page, "viewer.second_pane", "auto");
    // There the note of an entry has a row of its own, also for one without a note.
    await drawFirst(page);
    await page.setViewportSize({ width: 1000, height: 940 });
    await kept("bottom", "A narrow window");
    await page.setViewportSize({ width: 1920, height: 900 });
    await kept("right", "A wide window");
    if (read === "wrapped") await page.keyboard.press("y");
  }
  await change(page, "viewer.second_pane", "right");
  await at("right");
  for (const width of [1440, 1100, 620]) {
    await page.setViewportSize({ width, height: 900 });
    await frames(page);
    const cut = await second(page).evaluate((pane) => {
      const { left, right } = pane.getBoundingClientRect();
      return [...pane.querySelectorAll(".secondHead button")]
        .filter((button) => {
          const box = button.getBoundingClientRect();
          return !box.width || box.left < left - 1 || box.right > right + 1;
        })
        .map((button) => button.textContent);
    });
    assert.deepEqual(cut, [], `cut off in a window of ${width} px`);
  }
  await change(page, "viewer.second_pane", "auto");
  await page.setViewportSize(size);
  await page.keyboard.press("q");
  await gone(second(page));
}

// To the right where both fit at a readable width, and at the bottom elsewhere.
async function place(page, url, noted) {
  const size = page.viewportSize();
  for (const [width, at] of [
    [1920, "right"],
    [900, "bottom"],
  ]) {
    await page.setViewportSize({ width, height: 900 });
    await open(page, url);
    await page.locator(`.panes[data-place=${at}]`).waitFor();
  }
  await page.keyboard.press("q");
  // The setting for where a jump lands holds there too.
  await change(page, "viewer.jump_position", "top");
  await open(page, url);
  const code = second(page).locator(".code");
  await frames(page);
  const down = (await y(code, "function add200")) - (await code.boundingBox()).y;
  assert.ok(Math.abs(down) < 2, `the definition is ${down} px down`);
  await change(page, "viewer.jump_position", "usual");
  await page.keyboard.press("q");
  // In a low window with a note there is room for some lines of the definition,
  // and the line that is read is where it was after closing.
  for (const [width, height, least] of [
    [800, 500, 6],
    [620, 480, 5],
  ]) {
    await page.setViewportSize({ width, height });
    await page.goto(noted);
    const text = "return add249(count) + 250";
    await page.locator("#source .source").first().waitFor();
    await page.keyboard.press("Control+g");
    await page.getByLabel("Line number").fill(String(line(250) + 1));
    await page.keyboard.press("Enter");
    await point(page, text, "add249");
    const before = await y(main(page), text);
    await page.keyboard.press("v");
    const code = second(page).locator(".code");
    await code.locator(".currentRange").first().waitFor();
    await frames(page);
    const { height: row } = await rowAt(code, "function").boundingBox();
    const room = async (code) => Math.floor((await code.boundingBox()).height / row);
    const lines = [await room(code), await room(main(page))];
    assert.ok(lines[0] >= least && lines[1] >= 3, `${lines} lines fit at ${width}×${height}`);
    // The note gives way above it, and the pane takes its room below.
    const box = await main(page).boundingBox();
    const wanted = Math.min(before, box.y + box.height - row);
    const now = await y(main(page), text);
    assert.ok(Math.abs(now - wanted) <= 1.5, `Opening moved the line to ${now}, not ${wanted}`);
    await page.keyboard.press("q");
    await gone(second(page));
    await frames(page);
    const after = await y(main(page), text);
    assert.ok(Math.abs(after - before) <= 1.5, `Closing moved the line from ${before} to ${after}`);
  }
  await page.goto(noted);
  await page.locator("#source .source").first().waitFor();
  // The gaps between the cards put the path on no row of its own, which the code would miss.
  await page.setViewportSize({ width: 1024, height: 679 });
  const bars = await page.evaluate(() => {
    const { style } = document.querySelector(".workspace");
    const height = () => document.querySelector(".readerHead").offsetHeight;
    const now = height();
    style.setProperty("--space", "0px");
    const without = height();
    style.removeProperty("--space");
    return [now, without];
  });
  assert.equal(bars[0], bars[1], "the gaps gave the bar another row");
  // A note that was dragged to a large size leaves some of the code above the pane.
  await page.setViewportSize({ width: 900, height: 440 });
  await point(page, "return add0(count) + 1", "add0");
  await page.keyboard.press("v");
  await second(page).locator(".currentRange").first().waitFor();
  await change(page, "viewer.note_card_height", 100);
  await page.locator(".noteFrame").getByRole("button", { name: "Expand" }).click();
  await page.waitForFunction(() => {
    const [note, code] = [".note.expanded", "#source"].map((name) =>
      document.querySelector(name)?.getBoundingClientRect(),
    );
    const left = note && code.bottom - note.bottom;
    return left > 40 && left < 80;
  });
  await change(page, "viewer.note_card_height");
  await page.keyboard.press("q");
  await page.locator(".note.expanded").waitFor({ state: "detached" });
  await page.keyboard.press("q");
  await gone(second(page));
  await page.setViewportSize(size);
}

// The bar of an agent's show goes while the pane is open. The code goes up with its pane
// then, and stays there when the second one moves or closes.
async function dismissed(page, url, show) {
  const size = page.viewportSize();
  await page.setViewportSize({ width: 1920, height: 900 });
  await change(page, "viewer.second_pane", "right");
  await page.goto(url);
  await page.locator("#source .source").first().waitFor();
  const text = "return add249(count) + 250";
  const bar = page.locator(".agentBanner");
  for (const moves of [[], ["bottom", "right"]]) {
    show("counts.ts", line(250) + 1, "return add249");
    await bar.waitFor();
    await rowAt(main(page), text).waitFor();
    await point(page, text, "add249");
    await page.keyboard.press("v");
    await second(page).locator(".currentRange").first().waitFor();
    await frames(page);
    const open = await y(main(page), text);
    await bar.getByLabel("Dismiss agent update").click();
    await gone(bar);
    await frames(page);
    const now = await y(main(page), text);
    assert.ok(now < open - 10, `the bar gave no room: ${open} and ${now}`);
    const stays = async (what) => {
      await frames(page);
      const at = await y(main(page), text);
      assert.ok(Math.abs(at - now) <= 1.5, `${what} moved the line from ${now} to ${at}`);
    };
    for (const place of moves) {
      await page.keyboard.press("Shift+V");
      await page.locator(`.panes[data-place=${place}]`).waitFor();
    }
    if (moves.length) await stays("Moving there and back");
    await page.keyboard.press("q");
    await gone(second(page));
    await stays("Closing");
  }
  await change(page, "viewer.second_pane", "auto");
  await page.setViewportSize(size);
}

// A pane that opens with a sideways scroll bar moves its line by the height that the
// bar leaves.
async function movesWithBar(page, url) {
  const size = page.viewportSize();
  const code = second(page).locator(".code");
  for (const [width, height] of [
    [700, 900],
    [620, 700],
  ]) {
    await change(page, "viewer.second_pane", "right");
    await page.setViewportSize({ width, height });
    await open(page, url);
    await second(page).locator(".panBar").first().waitFor();
    const at = async () => {
      await frames(page);
      const down = (await y(code, "function add200")) - (await code.boundingBox()).y;
      return [down, await code.evaluate((el) => el.clientHeight)];
    };
    const [before, from] = await at();
    await page.keyboard.press("Shift+V");
    await page.locator(".panes[data-place=bottom]").waitFor();
    const [now, to] = await at();
    const wanted = (before * to) / from;
    assert.ok(Math.abs(now - wanted) < 1, `the line went to ${now}, not ${wanted}`);
    await page.keyboard.press("q");
    await gone(second(page));
  }
  await change(page, "viewer.second_pane", "auto");
  await page.setViewportSize(size);
}

// Past where the pane or a short reading list stops, the edge stays under the pointer
// until there, and what is saved is the size that shows.
async function limits(page, url) {
  const size = page.viewportSize();
  await page.setViewportSize({ width: 1100, height: 2000 });
  await open(page, url);
  // New rules for the sizes, in each step of a drag, would style the whole page again.
  const rules = () =>
    page.evaluateHandle(() =>
      document.adoptedStyleSheets
        .flatMap((sheet) => [...sheet.cssRules])
        .flatMap((layer) => [...(layer.cssRules ?? [])])
        .filter((rule) => /\.secondPane$|^\.reading:/.test(rule.selectorText)),
    );
  const sizes = await rules();
  await page.locator(".panes[data-place=bottom]").waitFor();
  for (const [name, edge, pane, way] of [
    ["Second pane height", ".secondEdge", ".secondPane", 1],
    ["Reading list height", ".listEdge", ".reading", -1],
  ]) {
    const low = way > 0;
    await page.setViewportSize({ width: 1100, height: low ? 800 : 2000 });
    await frames(page);
    const handle = page.locator(edge);
    const top = async () => {
      await page.evaluate(() => new Promise(requestAnimationFrame));
      return (await handle.boundingBox()).y;
    };
    const { x, y: from, width } = await handle.boundingBox();
    const to = (by) => page.mouse.move(x + width / 2, from + 4 + by);
    await to(0);
    await page.mouse.down();
    if (!low)
      for (let by = 1; by <= 10; by++) {
        await to(by);
        const moved = (await top()) - from;
        assert.ok(Math.abs(moved - by) < 1, `${name}: ${moved} after ${by}`);
      }
    await to(way * 1000);
    await page.mouse.up();
    await frames(page);
    const value = Number(await handle.getAttribute("aria-valuenow"));
    const shown = await page
      .locator(pane)
      .evaluate((el) => (100 * el.offsetHeight) / el.parentElement.offsetHeight);
    assert.ok(Math.abs(value - shown) < 0.5, `${name}: ${value} % is saved and ${shown} % shows`);
    const same = await page.evaluate(
      ([before, now]) => before.length === 3 && before.every((rule, i) => rule === now[i]),
      [sizes, await rules()],
    );
    assert.ok(same, `${name}: a drag made new rules for the sizes`);
    await handle.dblclick();
  }
  await page.setViewportSize(size);
  await page.keyboard.press("q");
  await gone(second(page));
}

export async function secondPane(page, root, env, rvw, browser) {
  const agent = fixture(root, env, rvw);
  const review = agent("submit", {
    repo: join(root, "second"),
    head: "new",
    base: "old",
    title: "Two places",
    mode: "non_blocking",
    items: [
      { path: "use.ts" },
      { path: "counts.ts", note: "- One of the points about this file.\n".repeat(9) },
    ],
  });
  const { review_id } = review;
  const [{ url }, noted] = review.items;
  const show = (path, n, quote) =>
    agent("show", { review_id, locations: [{ path, lines: [n, n], quote, reason: "Here" }] });
  await oneSide(page, url);
  await twoPlaces(page, url);
  await keysForLines(page, url);
  await paneInUse(page, url);
  await sameHeight(page, url);
  if (browser) {
    await documentKeys(page, url);
    await place(page, url, noted.url);
    await moves(page, url);
    await thereAndBack(page, url);
    await dismissed(page, url, show);
    await movesWithBar(page, url);
    await limits(page, url);
  }
  await versions(page, url, (head) => agent("revise", { review_id, head }), browser && show);
  agent("withdraw", { review_id });
}
