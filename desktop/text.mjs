import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { changeAndRead } from "./installation.mjs";
import { nameBox, point } from "./navigation.mjs";

// Every size at both ends, letters of unequal width, a font nobody has, and
// text around the code that grows alone. The code without anything beside it
// comes from the registry.
const looks = {
  smallest: {
    interface_scale: 75,
    code_scale: 50,
    line_spacing: 75,
    list_spacing: 75,
    tab_width: 1,
  },
  largest: {
    interface_scale: 150,
    code_scale: 300,
    line_spacing: 200,
    list_spacing: 200,
    tab_width: 8,
  },
  proportional: { code_font: "System", interface_font: "System", code_scale: 130 },
  // An object has the second of these names as well.
  missing: { code_font: 'No "such" font', interface_font: "constructor", tab_width: 16 },
  around: { interface_scale: 130 },
};

// Where two pictures of a part of the page differ, and what is there now.
function difference(page, box, ...pictures) {
  return page.evaluate(
    async ([box, ...pictures]) => {
      const [a, b] = await Promise.all(
        pictures.map(async (data) => {
          const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
          const image = await createImageBitmap(new Blob([bytes]));
          const { width, height } = image;
          const context = new OffscreenCanvas(width, height).getContext("2d");
          context.drawImage(image, 0, 0);
          return context.getImageData(0, 0, width, height);
        }),
      );
      const xs = [];
      const ys = [];
      const found = new Set();
      for (let i = 0; i < a.data.length; i += 4) {
        if ([0, 1, 2].every((n) => a.data[i + n] === b.data[i + n])) continue;
        const x = (i / 4) % a.width;
        const y = Math.floor(i / 4 / a.width);
        // One pixel in 50 is enough to name what is there.
        if (xs.push(x) % 50 === 1) {
          const at = document.elementFromPoint(
            box.x + (x * box.width) / a.width,
            box.y + (y * box.height) / a.height,
          );
          const cell = at?.closest(".number, .sign, .source, .marks") ?? at;
          found.add(`${at?.closest(".row")?.id ?? ""} ${cell?.className}`.trim());
        }
        ys.push(y);
      }
      const ends = (all) => all.reduce(([l, h], n) => [Math.min(l, n), Math.max(h, n)], [1e9, 0]);
      return `${xs.length} pixels, x ${ends(xs).join("-")}, y ${ends(ys).join("-")}: ${[...found].slice(0, 20).join(", ")}`;
    },
    [box, ...pictures.map((picture) => picture.toString("base64"))],
  );
}

// Sizes, fonts and hidden parts change while the code is open. Whatever
// belongs to a place in it stays there, and pointing still finds its text.
export async function textAndParts(page, { dir, git, agent, cli, copied }, phase) {
  // The largest code needs this much room for the names pointed at.
  await page.setViewportSize({ width: 1440, height: 900 });
  mkdirSync(dir);
  const write = (version) => {
    const lines = Array.from({ length: 300 }, (_, i) => `const keep${i} = tally(${i});`);
    lines[0] = "function tally(n, ...rest) { return n; }";
    lines[60] = `\ttally(60);\t// été ${version}`;
    lines[61] = "iiiiii(tally(61));";
    lines[64] = `x${"\tx;".repeat(24)}`;
    lines[292] = `z${"\tz;".repeat(24)}`;
    lines[62] = `\tconst long = "${"WIDE MMM ".repeat(60)}${version}"; // comment`;
    writeFileSync(join(dir, "sizes.ts"), `${lines.join("\n")}\n`);
  };
  for (let i = 100; i < 200; i++) writeFileSync(join(dir, `${i}`), "");
  write("old");
  writeFileSync(join(dir, "count.py"), "count = len([])\n");
  git("-C", dir, "init", "-q", "-b", "main");
  git("-C", dir, "add", ".");
  git("-C", dir, "commit", "-qm", "Before");
  write("new");
  const lines = Array.from({ length: 60 }, (_, i) => `${i} ${"word ".repeat(80)}`);
  writeFileSync(join(dir, "guide.md"), `${lines.join("\n\n")}\n`);
  // In capitals, the start that a card gets fills nine lines in a narrow font too.
  const help = lines.map((line) => `// ${line.toUpperCase()}`).join("\n");
  writeFileSync(join(dir, "card.ts"), `helped();\n${help}\nfunction helped() {}\n`);
  const review = agent("submit", {
    repo: dir,
    head: "WORKTREE",
    base: "HEAD",
    mode: "non_blocking",
    items: [
      { path: "sizes.ts", lines: [[61, 62]] },
      { path: "count.py" },
      { path: "guide.md", note: lines.join("\n\n") },
      { path: "card.ts" },
    ],
    summary: "In short",
  });
  const press = (key) => page.keyboard.press(key);
  const code = page.locator('.code[aria-label="sizes.ts"]');
  const panel = page.locator(".usagePanel");
  const field = page.locator(".blurb textarea");
  const name = (line, text) => nameBox(code, line, text, "head");
  const frames = () =>
    page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  // Each look replaces the one before it.
  let worn = {};
  async function wear(look) {
    const names = Object.keys({ ...worn, ...look });
    worn = look;
    if (!names.length) return;
    await changeAndRead(
      page,
      Object.fromEntries(names.map((name) => [`viewer.${name}`, look[name]])),
    );
    await frames();
  }
  const parts = JSON.parse(cli("config", "search", "viewer.show.", "--json"))
    .settings.map(({ key }) => key.replace("viewer.", ""))
    .filter((key) => key.startsWith("show."));
  assert.ok(parts.length > 9);
  // The one setting that two of them replaced leads to both.
  const signs = JSON.parse(cli("config", "search", "viewer.diff_signs", "--json")).settings;
  assert.deepEqual(
    signs.map(({ key }) => key),
    ["viewer.show.added_sign", "viewer.show.deleted_sign"],
  );
  looks.bare = Object.fromEntries(parts.map((part) => [part, false]));
  // Whether the rows of a list are as far apart as they are high.
  const rowsMeet = (rows) =>
    rows.evaluateAll((rows) => {
      const [first, second] = rows.map((row) => row.getBoundingClientRect());
      return Math.abs(first.bottom - second.top) < 1;
    });
  // The row at a height on the screen, and how many lines down it that is.
  const rowAt = (y) =>
    code.evaluate((el, y) => {
      for (const row of el.querySelectorAll(".row")) {
        const { top, bottom } = row.getBoundingClientRect();
        const line = parseFloat(getComputedStyle(el).lineHeight);
        if (y >= top && y < bottom) return [row.id, (y - top) / line];
      }
    }, y);
  async function centre(text) {
    await code.evaluate((el, text) => {
      const row = [...el.querySelectorAll(".row")].find((row) => row.textContent.includes(text));
      const { top, bottom } = row.getBoundingClientRect();
      const pane = el.getBoundingClientRect();
      el.scrollTop += (top + bottom - pane.top - pane.bottom) / 2;
    }, text);
    await frames();
  }

  // The notices of the changes would cover the code.
  const withoutNotices = () =>
    page.evaluate(() => {
      const sheet = new CSSStyleSheet();
      sheet.insertRule(".messages { visibility: hidden; }");
      document.adoptedStyleSheets.push(sheet);
    });

  // The notice of a change lies over the lower right corner for a while. In a wide font it
  // is high enough to cover a name, so it is dismissed before one is pointed at.
  async function dismissNotices() {
    await page.evaluate(() => {
      for (const button of document.querySelectorAll('.messages [aria-label="Dismiss"]'))
        button.click();
    });
    await page.locator(".messages > div").first().waitFor({ state: "detached" });
  }
  // What a name that cannot be pointed at has over it.
  const over = ({ x, top, bottom }) =>
    page.evaluate(
      ([x, y]) => {
        const el = document.elementFromPoint(x, y);
        return `${el?.parentElement?.className} > ${el?.className}: ${el?.textContent.slice(0, 80)}`;
      },
      [x, (top + bottom) / 2],
    );

  const problems = [];
  const check = (ok, ...what) => {
    if (!ok) problems.push(JSON.stringify(what));
  };
  for (const [split, wrap] of [
    [false, false],
    [true, false],
    [true, true],
  ]) {
    await page.goto(review.items[0].url);
    await code.locator(".source").first().waitFor();
    // The largest code needs the room.
    const files = page.getByRole("button", { name: "Toggle left panel" });
    if ((await files.getAttribute("aria-pressed")) === "true") await files.click();
    if ((await page.locator(".code.split").count()) !== Number(split)) await press("s");
    if ((await page.locator(".code.wrap").count()) !== Number(wrap)) await press("y");
    await page.locator(`.code${split ? ".split" : ":not(.split)"}${wrap ? ".wrap" : ""}`).waitFor();
    await frames();
    for (const [look, settings] of Object.entries(looks)) {
      const at = [look, split ? "split" : "unified", wrap ? "wrap" : "scroll"];
      // The pointer stays on its row, away from the edges of a low window.
      await centre("été");
      const [, y] = await point(page, "été", "tally");
      const before = await rowAt(y);
      await wear(settings);
      const after = await rowAt(y);
      check(
        before[0] === after?.[0] && Math.abs(before[1] - after[1]) < 0.1,
        ...at,
        "pointer",
        before,
        after,
      );
      // So does a list, on its name.
      await wear({});
      await point(page, "été", "tally");
      await press("w");
      await panel.locator(".results button").first().waitFor();
      await wear(settings);
      const tip = await panel.evaluate((el) => {
        const box = el.getBoundingClientRect();
        const { content, top, left, width, height } = getComputedStyle(el, "::before");
        const middle = (start, size) => parseFloat(start) + parseFloat(size) / 2;
        return {
          side: content !== "none" && el.dataset.arrow,
          x: box.left + el.clientLeft + middle(left, width),
          y: box.top + el.clientTop + middle(top, height),
          box: { left: box.left, right: box.right, top: box.top, bottom: box.bottom },
        };
      });
      const target = await name("été", "tally");
      check(
        tip.side === "left"
          ? tip.y >= target.top - 1 && tip.y <= target.bottom + 1
          : tip.x >= target.left - 1 && tip.x <= target.right + 1,
        ...at,
        "list",
        tip,
        target,
      );
      check(await rowsMeet(panel.locator(".results button")), ...at, "rows");
      await press("Escape");
      await panel.waitFor({ state: "detached" });
      // Pointing finds the name in plain letters and after a tab, and a drag
      // takes what it was drawn over.
      await dismissNotices();
      for (const [line, number] of [
        ["iiiiii", "61"],
        ["été", "60"],
      ]) {
        await point(page, line, "tally").catch(async () =>
          check(false, ...at, "point", line, await over(await name(line, "tally"))),
        );
        const [from, to] = [await name(line, "tally"), await name(line, number)];
        await page.mouse.move(from.left + 0.5, (from.top + from.bottom) / 2);
        await page.mouse.down();
        await page.mouse.move(to.right - 0.5, (to.top + to.bottom) / 2, { steps: 3 });
        await page.mouse.up();
        await copied(`tally(${number}`).catch(async () =>
          check(false, ...at, "copy", await page.evaluate(() => window.copied)),
        );
        await press("Escape");
      }
      // The longest line can be reached to its end.
      if (!wrap) {
        const room = await code
          .locator("[data-side=head] .source")
          .filter({ hasText: "WIDE" })
          .first()
          .evaluate(async (el) => {
            const { left, right } = el.getBoundingClientRect();
            const scroll = (deltaX) =>
              el.dispatchEvent(
                new WheelEvent("wheel", {
                  deltaX,
                  clientX: left + 1,
                  bubbles: true,
                  cancelable: true,
                }),
              );
            scroll(1e6);
            await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
            const ink = el.querySelector(".ink").getBoundingClientRect().right;
            scroll(-1e6);
            return [right - ink, parseFloat(getComputedStyle(el).fontSize)];
          });
        // Where letters differ in width, how much is left depends on the font.
        const most = look === "proportional" ? Infinity : 4 * room[1];
        check(room[0] >= 0 && room[0] < most, ...at, "end", room);
      }
      await wear({});
    }
    // The narrowest panes at the largest size: a name can be cut in two by the
    // end of its line, or be out of view to the side.
    if (split) {
      await page.setViewportSize({ width: 1024, height: 677 });
      await withoutNotices();
      await centre("iiiiii");
      await point(page, "iiiiii", "tally");
      await wear(looks.largest);
      await centre("iiiiii");
      const parts = () =>
        code
          .locator("[data-side=head] .source")
          .filter({ hasText: "iiiiii" })
          .first()
          .evaluate((el) => {
            const box = el.getBoundingClientRect();
            const at = el.textContent.indexOf("tally");
            const range = document.createRange();
            const letters = [];
            const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
            for (let node = walker.nextNode(); node; node = walker.nextNode())
              for (let i = 0; i < node.length; i++) {
                range.setStart(node, i);
                range.setEnd(node, i + 1);
                const { left, right, top, bottom } = range.getBoundingClientRect();
                letters.push({ left, right, y: (top + bottom) / 2 });
              }
            return { box, first: letters[at], cut: letters[at + 4], last: letters[at + 7] };
          });
      const at = await parts();
      if (!wrap) {
        await page.mouse.move(at.box.left + 9, at.first.y);
        await page.mouse.wheel(at.last.right - at.box.right + 20, 0);
        await frames();
      }
      const { first, cut, last } = await parts();
      const where = [split, wrap, "narrow", first, cut, last];
      if (wrap) check(cut.y > first.y || last.y > first.y, ...where, "on one line");
      for (const letter of [first, cut]) {
        await page.mouse.move((letter.left + letter.right) / 2, letter.y);
        await page
          .waitForFunction(
            () => CSS.highlights.get("follow")?.values().next().value?.toString() === "tally",
          )
          .catch(() => check(false, ...where, "point"));
      }
      await page.mouse.move(first.left + 0.5, first.y);
      await page.mouse.down();
      await page.mouse.move(last.right - 0.5, last.y, { steps: 3 });
      await page.mouse.up();
      await copied("tally(61").catch(async () =>
        check(false, ...where, "copy", await page.evaluate(() => window.copied)),
      );
      await press("Escape");
      await wear({});
      await page.setViewportSize({ width: 1440, height: 900 });
    }
    // A wrapped line that needs fewer rows still ends under the pointer.
    for (const [text, before, after] of [
      ["WIDE", {}, { code_scale: 60 }],
      ["x;", { tab_width: 16 }, { tab_width: 1 }],
    ]) {
      if (!wrap) break;
      await wear(before);
      await centre(text);
      const { x, y, width, height } = await code
        .locator("[data-side=head] .source")
        .filter({ hasText: text })
        .boundingBox();
      const end = y + height - 5;
      await page.mouse.move(x + width / 2, end);
      const [row] = await rowAt(end);
      await wear(after);
      check((await rowAt(end))?.[0] === row, text, "end of a wrapped line", row, await rowAt(end));
      await wear({});
    }
    // The last lines move away from the pointer's row when one of them grows,
    // also after a drag of the overview to the end.
    if (wrap) {
      await wear({ tab_width: 1 });
      const { x, y } = await page.locator(".viewport").boundingBox();
      await page.mouse.move(x + 3, y + 3);
      await page.mouse.down();
      await page.mouse.move(x + 3, 890, { steps: 2 });
      await page.mouse.up();
      const [, over] = await point(page, "keep288 ", "tally");
      const before = await rowAt(over);
      await wear({ tab_width: 16 });
      check((await rowAt(over))?.[0] === before[0], "end of the file", before, await rowAt(over));
      await wear({});
    }
  }

  assert.deepEqual(problems, []);
  phase("client parts and lists");

  await page.goto(review.items[0].url);
  await code.locator(".source").first().waitFor();
  if (await page.locator(".code.split").count()) await press("s");
  if (await page.locator(".code.wrap").count()) await press("y");
  await page.locator(".code:not(.split, .wrap)").waitFor();

  // Each part goes when its own setting is off, and only then.
  await withoutNotices();
  await point(page, "été", "tally");
  // The card waits for its delay, and the rows above the listed ones come in a
  // second answer. Either would look like a part that changed.
  await page.locator(".signature[data-declaration]").waitFor();
  await page.waitForFunction(
    (pane) => {
      const { left, top, bottom } = pane.getBoundingClientRect();
      return [top + 2, bottom - 2].every((y) =>
        document.elementFromPoint(left + 9, y)?.closest(".row"),
      );
    },
    await code.elementHandle(),
  );
  await frames();
  // The edge of the side panel lies over the first pixels of the code. Chrome
  // may round the colours there differently when it draws them again.
  const edge = await page.locator(".panelEdge").boundingBox();
  const { x, y, width } = await page.locator(".canvas").boundingBox();
  const left = edge.x + edge.width;
  // The status bar too, with its keys.
  const clip = { x: left, y, width: x + width - left, height: page.viewportSize().height - y };
  const picture = () => page.screenshot({ clip });
  const whole = await picture();
  for (const part of parts) {
    await wear({ [part]: false });
    assert.ok(!whole.equals(await picture()), `${part} is still drawn`);
  }
  await wear({});
  const again = await picture();
  if (!whole.equals(again))
    assert.fail(`a part did not come back: ${await difference(page, clip, whole, again)}`);

  // Without anything beside the code, keys and the mouse still choose lines
  // to comment on, and the marks of the comments stay clear of the code.
  await wear(looks.bare);
  // Without the status bar its commands are in the list, with their keys, and
  // the Comments menu still opens.
  const buttons = page.locator("footer > button:visible, button:not([role=option]) kbd:visible");
  assert.equal(await buttons.count(), 0);
  assert.equal(await page.locator("footer").evaluate((el) => el.clientHeight), 0);
  await press("t");
  await page.locator(".feedbackRows:focus").waitFor();
  await press("Escape");
  await press("?");
  await page.getByRole("option", { name: "Check off" }).locator("kbd").first().waitFor();
  await press("Escape");
  const at = await name("keep55 ", "keep55");
  const to = await name("keep57 ", "keep57");
  for (const [body, lines, choose] of [
    ["by key", [61, 62], () => press("Shift+ArrowDown")],
    [
      "by mouse",
      [56, 58],
      async () => {
        await page.mouse.move(at.left + 1, (at.top + at.bottom) / 2);
        await page.mouse.down();
        await page.mouse.move(to.right - 1, (to.top + to.bottom) / 2, { steps: 3 });
        await page.mouse.up();
      },
    ],
  ]) {
    await choose();
    await press("c");
    await field.fill(body);
    await field.press("Control+Enter");
    await field.waitFor({ state: "detached" });
    const { threads } = agent("status", { review_id: review.review_id });
    const { original } = threads.find((t) => t.comments[0].body === body);
    assert.deepEqual(original.data.lines, lines, body);
  }
  // The marks are drawn again whenever a comment arrives.
  await page.waitForFunction(() => {
    const mark = document.querySelector(".code .marker > *")?.getBoundingClientRect();
    const sign = document.querySelector(".code .sign")?.getBoundingClientRect();
    return mark?.width && sign?.width && mark.right <= sign.left;
  });

  // A comment and an agent note on a changed line leave its plus and the
  // longest line numbers in view, in the narrowest gutters too.
  const { review_id } = review;
  const post = (line, body) =>
    page.evaluate(
      async (comment) => {
        const { owner } = await import("/session.js");
        const answer = await owner("comment", comment);
        if (!answer.ok) throw Error(await answer.text());
      },
      {
        review_id,
        revision: 1,
        push: false,
        body,
        anchor: { path: "sizes.ts", side: "head", lines: [line, line] },
      },
    );
  for (let i = 0; i < 10; i++) await post(61, "beside a note");
  const note = { path: "sizes.ts", lines: [61, 61], quote: "tally(60)", body: "A note" };
  agent("annotate", { review_id, set: "Sizes", notes: [note] });
  const changed = code.locator(".row").filter({ hasText: "été new" });
  await changed.locator(".marker").nth(1).waitFor();
  for (const layout of ["unified", "split"]) {
    if (layout === "split") await press("s");
    await page.locator(`.code${layout === "split" ? ".split" : ":not(.split)"}`).waitFor();
    for (const look of [
      {},
      { interface_scale: 150, code_scale: 50, line_spacing: 200 },
      { interface_scale: 75, code_scale: 50 },
    ])
      for (const numbers of [true, false]) {
        await wear({ ...look, "show.line_numbers": numbers });
        await centre("été new");
        const [marks, plus, digits, fits, gap] = await changed.evaluate((row) => {
          const range = document.createRange();
          const [mark, note] = row.querySelectorAll(".marker > *");
          range.selectNodeContents(mark);
          const [box, count] = [mark, range].map((el) => el.getBoundingClientRect());
          // The count is inside its mark, and both marks can be hit.
          const fits =
            /^1\d$/.test(mark.textContent) &&
            count.left >= box.left &&
            count.right <= box.right &&
            Math.min(box.width, note.getBoundingClientRect().width) > 7.9;
          range.selectNodeContents(row.querySelector(".head .sign").firstChild);
          const ends = [...row.querySelectorAll(".marker > *")].map(
            (mark) => mark.getBoundingClientRect().right,
          );
          const { left } = range.getBoundingClientRect();
          // Numbers end at the same place, and the file has three digits.
          const number = [
            ...document.querySelectorAll(".code [data-side=head] > .number:first-child"),
          ].find((el) => el.textContent);
          range.selectNodeContents(number);
          const { right, width } = range.getBoundingClientRect();
          // The stripe of listed lines takes the first 4px of the row.
          const gap = box.left - row.querySelector(".head").getBoundingClientRect().left - 4;
          return [
            Math.max(...ends),
            left,
            right - (3 * width) / number.textContent.length,
            fits,
            gap,
          ];
        });
        check(gap > 0.9, layout, look, numbers, "the mark over the stripe", gap);
        check(fits, layout, look, numbers, "the count or the size of the marks");
        if (numbers)
          check(marks <= digits + 0.5, layout, look, "marks over the number", marks, digits);
        check(marks <= plus + 0.5, layout, look, numbers, "marks over the plus", marks, plus);
      }
  }
  assert.deepEqual(problems, []);
  await press("s");
  await page.locator(".code:not(.split)").waitFor();
  // Without the old numbers, Unified has one column of them. Removed lines keep theirs.
  const numbers = (text) =>
    code
      .locator(".row")
      .filter({ hasText: text })
      .evaluate((row) => {
        const shown = [...row.querySelectorAll(".number")].filter(
          (el) =>
            el.textContent &&
            el.getClientRects().length &&
            getComputedStyle(el).color !== "rgba(0, 0, 0, 0)",
        );
        const code = row.querySelector(".source").getBoundingClientRect().left;
        return { shown: shown.map((el) => el.textContent), code };
      });
  const rows = ["keep59 ", "été old", "été new"];
  const seen = async () => Promise.all(rows.map(numbers));
  await wear({});
  await centre("été new");
  const both = await seen();
  await wear({ "show.old_line_numbers": false });
  await centre("été new");
  const single = await seen();
  assert.deepEqual(
    [both, single].map((all) => all.map(({ shown }) => shown)),
    [
      [["60", "60"], ["61"], ["61"]],
      [["60"], ["61"], ["61"]],
    ],
  );
  for (const all of [both, single]) assert.equal(new Set(all.map(({ code }) => code)).size, 1);
  assert.ok(single[0].code < both[0].code - 10);
  await wear({});
  agent("annotate", { review_id, set: "Sizes", clear: true });

  // Lists that draw only the rows in view keep them there, one below the other.
  const files = page.getByRole("button", { name: "Toggle left panel" });
  if ((await files.getAttribute("aria-pressed")) === "false") await files.click();
  const tree = page.getByRole("tree", { name: "Files" });
  const second = (list) =>
    list.evaluate((el) => {
      const { left, top } = el.getBoundingClientRect();
      const { height } = el.querySelector("button").getBoundingClientRect();
      const row = document.elementFromPoint(left + 60, top + 1.5 * height)?.closest("button");
      return row && (row.title || row.dataset.path || row.textContent);
    });
  for (let i = 0; i < 20; i++) await post(100 + i, `Comment ${i}`);
  const feedback = page.locator(".feedbackRows");
  // Whether the chosen row of a list is in view.
  const inView = (list) =>
    list.evaluate((el) => {
      const row = el.querySelector(".cursor, .chosen, .current")?.getBoundingClientRect();
      const { top, bottom } = el.getBoundingClientRect();
      return !!row && row.top > top - 1 && row.bottom < bottom + 1;
    });
  const lastInView = async (list) => {
    const { x, y, height } = await list.boundingBox();
    await page.mouse.click(x + 60, y + height - 4);
    await list.locator(".chosen").waitFor();
  };
  // The end of the next search arrives when `finishSearch` is called.
  const holdSearch = () =>
    page.evaluate(() => {
      const fetch = window.fetch;
      window.fetch = async (url, init) => {
        const answer = await fetch(url, init);
        if (!String(url).endsWith("/owner/search")) return answer;
        window.fetch = fetch;
        const lines = (await answer.text()).trim().split("\n");
        const end = lines.pop();
        const body = new ReadableStream({
          start(stream) {
            const send = (line) => stream.enqueue(new TextEncoder().encode(`${line}\n`));
            for (const line of lines) send(line);
            window.finishSearch = () => {
              send(end);
              stream.close();
            };
          },
        });
        return new Response(body, answer);
      };
    });
  // Folded, it leaves the files as much room at any height of the rows.
  const reading = page.locator(".reading .heading");
  await reading.click();
  // `choose` chooses the last row in view, and `grow` replaces the list with
  // one that goes on after the same rows.
  for (const [list, open, choose, grow] of [
    [
      tree,
      async () => {
        await tree.locator("[data-path]").first().waitFor();
        await tree.focus();
        await press("Home");
      },
      async () => {
        await tree.focus();
        await press("End");
      },
    ],
    [
      panel.locator(".results"),
      async () => {
        // The list has room for all its rows under a name this high up.
        await centre("été");
        await code.evaluate((el) => {
          el.scrollTop += 250;
        });
        await point(page, "été", "tally");
        await press("w");
      },
      async () => {
        const uses = panel.locator(".results");
        await uses.evaluate((el) => {
          el.scrollTop = 47 * el.querySelector("button").getBoundingClientRect().height;
        });
        await lastInView(uses);
        await frames();
        // A chosen row that was cut off comes back by the part that is missing.
        const place = () => uses.evaluate((el) => el.scrollTop);
        const whole = await place();
        await uses.evaluate((el) => {
          el.scrollTop -= 6;
        });
        await frames();
        await lastInView(uses);
        await frames();
        assert.ok(Math.abs((await place()) - whole) <= 1, `${await place()} after ${whole}`);
        // This list grows with its rows, so nothing has to move.
        const before = await second(uses);
        await wear({ interface_scale: 85 });
        assert.equal(await second(uses), before);
        await wear({ interface_scale: 75 });
      },
      async () => {
        const count = await panel.locator(".locationCount").textContent();
        await panel.getByRole("button", { name: "More uses" }).click();
        await page.waitForFunction((count) => {
          const now = document.querySelector(".usagePanel .locationCount").textContent;
          return parseInt(now.split("/")[1], 10) > parseInt(count.split("/")[1], 10);
        }, count);
      },
    ],
    [
      page.locator(".locations .results"),
      async () => {
        await holdSearch();
        await press("Control+Shift+f");
        const search = page.getByLabel("Search in all files", { exact: true });
        await search.fill("tally");
        await search.press("Enter");
      },
      () => lastInView(page.locator(".locations .results")),
      async () => {
        const searching = page.locator(".locationHeader").filter({ hasText: "Searching… 100%" });
        await searching.waitFor();
        await page.evaluate(() => window.finishSearch());
        await searching.waitFor({ state: "detached" });
      },
    ],
    [
      feedback,
      async () => {
        await press("Escape");
        await press("t");
      },
      async () => {
        for (let i = 0; i < 22; i++) await press("ArrowDown");
      },
    ],
  ]) {
    await wear({ interface_scale: 75 });
    await open();
    const rows = list.locator("button");
    await rows.nth(1).waitFor();
    await list.evaluate((el) => {
      el.scrollTop = 1000;
    });
    await frames();
    const before = await second(list);
    const height = () => rows.first().evaluate((el) => el.getBoundingClientRect().height);
    const small = await height();
    await wear({ interface_scale: 150 });
    assert.ok(before);
    assert.equal(await second(list), before);
    assert.ok(await rowsMeet(rows));
    assert.ok(Math.abs((await height()) - 2 * small) < 1);
    // The rows alone, in a list that keeps its size.
    for (const [list_spacing, times] of [
      [75, 1.5],
      [200, 4],
    ]) {
      await wear({ interface_scale: 150, list_spacing });
      assert.equal(await second(list), before, `${list_spacing}%`);
      assert.ok(await rowsMeet(rows), `${list_spacing}%`);
      assert.ok(Math.abs((await height()) - times * small) < 1, `${list_spacing}%`);
    }
    if (choose) {
      await wear({ interface_scale: 75 });
      await choose();
      await frames();
      assert.ok(await inView(list));
      // It stays in view when only the window gets shorter, or the rows get higher.
      await page.setViewportSize({ width: 1440, height: 500 });
      await frames();
      assert.ok(await inView(list), `${await list.getAttribute("class")} in a shorter window`);
      await page.setViewportSize({ width: 1440, height: 900 });
      await frames();
      await wear({ interface_scale: 150 });
      assert.ok(await inView(list), `${await list.getAttribute("class")} lost its chosen row`);
      // A row the reader scrolled away from is not brought back.
      await list.evaluate((el) => {
        el.scrollTop = 0;
      });
      await frames();
      await wear({});
      assert.equal(await list.evaluate((el) => el.scrollTop), 0);
      await grow?.();
      await frames();
      assert.equal(await list.evaluate((el) => el.scrollTop), 0, "more rows moved the list");
    }
    await press("Escape");
  }
  // A file marked as read has a row like the one after it, at the least and the most room.
  const mark = (read) =>
    page.evaluate(
      async ([review_id, read]) => {
        const { owner } = await import("/session.js");
        const mark = { path: "card.ts", read };
        const answer = await owner("read_files", { review_id, revision: 1, mark });
        if (!answer.ok) throw Error(await answer.text());
      },
      [review_id, read],
    );
  await mark(true);
  const heights = [];
  for (const look of [
    { interface_scale: 75, list_spacing: 75 },
    { interface_scale: 150, list_spacing: 200 },
  ]) {
    await wear(look);
    await tree.focus();
    await press("End");
    await frames();
    await tree.locator('[data-path="card.ts"]').getByLabel("Read", { exact: true }).waitFor();
    const [marked, plain, icon] = await tree.evaluate((tree) => {
      const row = (path) => tree.querySelector(`[data-path="${path}"]`);
      const shape = (path) => {
        const { top, height } = row(path).getBoundingClientRect();
        const name = row(path).querySelector(".cut");
        const text = name.getBoundingClientRect();
        const { fontSize } = getComputedStyle(name);
        return { height, fontSize, text: text.top - top, tall: text.height };
      };
      const { height } = row("card.ts")
        .querySelector('[aria-label="Read"]')
        .getBoundingClientRect();
      return [shape("card.ts"), shape("count.py"), height];
    });
    assert.deepEqual(
      Object.values(marked).map((n) => Math.round(parseFloat(n))),
      Object.values(plain).map((n) => Math.round(parseFloat(n))),
    );
    assert.ok(icon > 0 && icon < marked.height, `a mark of ${icon} px in ${marked.height} px`);
    assert.ok(await rowsMeet(tree.locator('[data-path="card.ts"], [data-path="count.py"]')));
    heights.push(marked.height);
  }
  assert.ok(Math.abs(heights[1] - (heights[0] * 2 * 200) / 75) < 1, `${heights}`);
  await mark(false);
  await wear({});
  await reading.click();
  // Comments opened again starts at its top, and a change leaves it there.
  await press("t");
  await feedback.locator("button").first().waitFor();
  await feedback.evaluate((el) => {
    el.scrollTop = 1e6;
  });
  await frames();
  // The choice goes along, so Enter opens a comment that is in view.
  assert.ok(await inView(feedback));
  const chosen = feedback.locator('[aria-selected="true"]');
  assert.equal(
    await feedback.getAttribute("aria-activedescendant"),
    await chosen.getAttribute("id"),
  );
  const chose = await chosen.locator("small").textContent();
  await press("Enter");
  await page.locator(".blurbTitle b").getByText(chose, { exact: true }).waitFor();
  await press("Escape");
  await press("t");
  await feedback.locator("button").first().waitFor();
  assert.equal(await feedback.evaluate((el) => el.scrollTop), 0);
  await wear({ interface_scale: 75 });
  assert.equal(await feedback.evaluate((el) => el.scrollTop), 0);
  await press("Escape");
  await wear({});
  // The explorer has its rows when it is shown again, also when a filter has
  // changed them in between.
  const include = page.locator(".files input").first();
  for (const filter of ["", "1*"]) {
    await tree.evaluate((el) => {
      el.scrollTop = 1000;
    });
    await frames();
    await files.click();
    await tree.waitFor({ state: "hidden" });
    if (filter) {
      const listed = page.waitForResponse("**/owner/file_tree");
      await include.evaluate((el, value) => {
        el.value = value;
        el.dispatchEvent(new Event("input", { bubbles: true }));
      }, filter);
      await (await listed).finished();
    } else {
      await press("Control+p");
      await page.keyboard.type("count.py");
      // Enter opens nothing until the files have arrived.
      await page.locator(".finder .chosen").filter({ hasText: "count.py" }).waitFor();
      await press("Enter");
      await page.locator('.code[aria-label="count.py"] .source').first().waitFor();
    }
    await frames();
    await files.click();
    await tree.waitFor();
    await frames();
    assert.ok(await second(tree), `the explorer is blank after ${filter || "a file"}`);
  }

  // The longer texts have sizes of their own, at both ends and as they were.
  const size = (selector, name = "fontSize") =>
    page
      .locator(selector)
      .first()
      .evaluate((el, name) => parseFloat(getComputedStyle(el)[name]), name);
  const item = page.locator(".item").first();
  const row = () => item.evaluate((el) => el.getBoundingClientRect().height);
  const usual = await row();
  await press("t");
  await press("Enter");
  await page.locator(".reply .markdown").first().waitFor();
  const comment = await size(".reply .markdown");
  await wear({ prose_scale: 200, list_spacing: 200 });
  assert.equal(await size(".reply .markdown"), 2 * comment);
  assert.ok(Math.abs((await row()) - 2 * usual) < 1);
  await press("Escape");
  await wear({});

  await page.goto(review.items[2].url);
  await page.locator(".note.expanded").waitFor();
  await page.locator(".document article").waitFor();
  // Under Summary only a note that a person opened stays open.
  for (const name of ["Collapse", "Expand"])
    await page.locator(".noteFrame").getByRole("button", { name, exact: true }).click();
  await page.locator(".summaryToggle").click();
  await page.locator(".summary .markdown").first().waitFor();
  const texts = [".note", ".document article", ".summary .contents"];
  const sizes = () => Promise.all(texts.map((text) => size(text)));
  const [before, tall] = [await sizes(), 900 * 0.4];
  assert.equal(await size(".noteFrame", "height"), tall);
  const wide = await size(".document article", "width");
  // The pane without its padding.
  const pane = () =>
    page.locator(".document").evaluate((el) => {
      const { paddingLeft, paddingRight } = getComputedStyle(el);
      return el.clientWidth - parseFloat(paddingLeft) - parseFloat(paddingRight);
    });
  for (const [prose_scale, note_height, document_width] of [
    [75, 10, 40],
    [200, 80, 0],
  ]) {
    await wear({ prose_scale, note_height, document_width });
    const now = await sizes();
    for (const [i, text] of texts.entries())
      assert.ok(Math.abs(now[i] - (before[i] * prose_scale) / 100) < 0.1, text);
    assert.equal(await size(".noteFrame", "height"), (900 * note_height) / 100);
    const width = await size(".document article", "width");
    const expected = document_width ? (wide * 0.75 * document_width) / 90 : await pane();
    assert.ok(Math.abs(width - expected) < 1, `${width} px instead of ${expected}`);
  }
  // In a small window it ends above the status line, with some of the page between them.
  await page.setViewportSize({ width: 760, height: 640 });
  await frames();
  const shown = await page.locator(".noteFrame").boundingBox();
  const foot = await page.locator("footer").boundingBox();
  assert.ok(shown.y + shown.height + 20 < foot.y, `${shown.y + shown.height} px and ${foot.y} px`);
  await page.setViewportSize({ width: 1440, height: 900 });
  await wear({});

  await page.goto(review.items[3].url);
  const card = page.locator(".signature .documentation");
  for (const [card_lines, shown] of [
    [undefined, [9, 5]],
    [1, [1, 1]],
    [3, [3, 2]],
  ]) {
    await wear({ card_lines });
    await page.mouse.move(0, 0);
    await card.waitFor({ state: "detached" });
    await point(page, "helped();", "helped", "head", page.locator('.code[aria-label="card.ts"]'));
    await card.waitFor();
    // Above the name it has fewer lines than beside it.
    const [lines, ...most] = await card.evaluate((el) => {
      const style = getComputedStyle(el);
      const lines = (el.clientHeight - parseFloat(style.paddingTop)) / parseFloat(style.lineHeight);
      const { classList } = el.closest(".signature");
      const above = classList.contains("aboveSource");
      const most = [false, true].map((above) => {
        classList.toggle("aboveSource", above);
        return Number(style.webkitLineClamp);
      });
      classList.toggle("aboveSource", above);
      return [Math.round(lines) === most[Number(above)], ...most];
    });
    assert.deepEqual([lines, ...most], [true, ...shown]);
  }
  await wear({});

  // The offline reference keeps its first line.
  await page.goto(review.items[1].url);
  const python = page.locator('.code[aria-label="count.py"]');
  await python.locator(".source").first().waitFor();
  await point(page, "count =", "len", "head", python);
  await press("g");
  const reader = page.locator("dialog.reference[open] .refSource");
  await reader.waitFor();
  const firstLine = () =>
    reader.evaluate((el) => {
      const { left, top } = el.getBoundingClientRect();
      return document.elementFromPoint(left + 20, top + 3).closest(".refLine")?.dataset.sourceLine;
    });
  await reader.evaluate((el) => {
    el.scrollTop = 40_000;
  });
  await frames();
  const line = await firstLine();
  assert.ok(Number(line) > 1500);
  await wear({ interface_scale: 150 });
  assert.equal(await firstLine(), line);
  await press("Escape");
  await wear({});
  await page.goto(review.items[0].url);
  await code.locator(".source").first().waitFor();

  // A repository's own tab width counts in its window only, and so does its glow.
  const tabs = () => code.evaluate((el) => getComputedStyle(el).tabSize);
  await wear({ tab_width: 6 });
  assert.equal(await tabs(), "6");
  const glow = (color) =>
    page.waitForFunction(
      (color) => getComputedStyle(document.documentElement).getPropertyValue("--glow") === color,
      color,
    );
  cli("config", "set", "--repo", dir, "viewer.tab_width=2", "viewer.glow=#123456");
  await page.waitForFunction(
    () => getComputedStyle(document.querySelector(".code")).tabSize === "2",
  );
  await glow("#123456ff");
  await page.reload();
  await page.waitForFunction(() => {
    const code = document.querySelector(".code");
    return code && getComputedStyle(code).tabSize === "2";
  });
  for (const key of ["viewer.tab_width", "viewer.glow"]) cli("config", "unset", "--repo", dir, key);
  await page.waitForFunction(
    () => getComputedStyle(document.querySelector(".code")).tabSize === "6",
  );
  await glow("#2f5866");

  // The key chooses over the setting, until the setting changes. That also
  // counts for a change while the window was closed.
  const wrapped = (on) => page.locator(on ? ".code.wrap" : ".code:not(.wrap)").waitFor();
  const heard = (value) =>
    page.waitForFunction((v) => localStorage.getItem("rvw.wrap.setting") === v, value);
  cli("config", "set", "viewer.wrap_lines=true");
  await wrapped(true);
  await press("y");
  await wrapped(false);
  await page.reload();
  await code.locator(".source").first().waitFor();
  await frames();
  await wrapped(false);
  cli("config", "unset", "viewer.wrap_lines");
  await heard("false");
  await frames();
  await wrapped(false);
  await page.goto("about:blank");
  cli("config", "set", "viewer.wrap_lines=true");
  await page.goto(review.items[0].url);
  await wrapped(true);
  cli("config", "unset", "viewer.wrap_lines");
  await wrapped(false);

  // The next window starts in the kept sizes before it has read any setting,
  // and skips a kept value it did not write.
  await wear({ code_scale: 200, line_spacing: 150, list_spacing: 150, document_width: 0 });
  await page.route("**/owner/find_settings", (route) => route.abort());
  await page.evaluate(() => {
    const kept = JSON.parse(localStorage.getItem("rvw.text"));
    kept.css["line-spacing"] = "1; color: red";
    kept.css["code-font"] = "url(//example.invalid/x)";
    localStorage.setItem("rvw.text", JSON.stringify(kept));
  });
  await page.reload();
  await code.locator(".source").first().waitFor();
  const root = await page.evaluate(() =>
    ["code-scale", "list-spacing", "document-width", "line-spacing", "code-font"].map((name) =>
      document.adoptedStyleSheets[0].cssRules[0].cssRules[0].style.getPropertyValue(`--${name}`),
    ),
  );
  assert.deepEqual(root, ["2", "1.5", "100cqw", "", ""]);
  await page.unroute("**/owner/find_settings");

  // The window takes its compact form when the interface needs the room.
  await page.setViewportSize({ width: 1024, height: 677 });
  await page.reload();
  await code.locator(".source").first().waitFor();
  const list = page.locator(".workspace > aside");
  assert.ok(await list.isVisible());
  await wear({ interface_scale: 105 });
  assert.ok(await rowsMeet(list.locator("[data-path]")));
  await wear({});
  await tree.evaluate((el) => {
    el.scrollTop = 1000;
  });
  await frames();
  const kept = await second(tree);
  await wear({ interface_scale: 120 });
  await list.waitFor({ state: "hidden" });
  await wear({});
  await list.waitFor();
  assert.ok(kept);
  assert.equal(await second(tree), kept);
  // Also when it is shown at the size that hid it.
  await wear({ interface_scale: 120 });
  await list.waitFor({ state: "hidden" });
  await files.click();
  await list.waitFor();
  await frames();
  assert.equal(await second(tree), kept);
  await files.click();
  await wear({});
  await list.waitFor();
  // The style sheets agree when the window opens at that size.
  await wear({ interface_scale: 120 });
  await page.reload();
  await code.locator(".source").first().waitFor();
  assert.equal(await list.evaluate((el) => getComputedStyle(el).position), "absolute");
  await wear({});

  // So does the row under the pointer when wider letters wrap the buttons
  // above the code and leave its width as it was.
  for (const width of [900, 1220, 1260]) {
    await page.setViewportSize({ width, height: 677 });
    await frames();
    const [, y] = await point(page, "été", "tally");
    const [row] = await rowAt(y);
    await wear({ interface_font: "Commit Mono" });
    assert.equal((await rowAt(y))?.[0], row, `${width} px`);
    await wear({});
  }
  await page.setViewportSize({ width: 1440, height: 900 });
  await interfaceFont(page, code);
}

// The app brings Inter, also where another version is installed, and draws nothing before
// the font has arrived. Without it the app still opens.
async function interfaceFont(page, code) {
  const file = "**/assets/inter-*.woff2";
  let lose;
  const lost = new Promise((done) => {
    lose = done;
  });
  await page.route(file, async (route) => {
    await lost;
    await route.abort();
  });
  await page.reload({ waitUntil: "commit" });
  await page.waitForFunction(() => document.fonts.status === "loading");
  assert.equal(await page.locator("#root > *").count(), 0);
  lose();
  await code.locator(".source").first().waitFor();
  await page.unroute(file);
  await page.reload();
  await code.locator(".source").first().waitFor();
  const font = await page.evaluate(() => {
    const width = (text, style) => {
      const el = document.createElement("span");
      el.textContent = text;
      el.style.cssText = `position: absolute; white-space: pre; ${style}`;
      document.body.append(el);
      const { width } = el.getBoundingClientRect();
      el.remove();
      return width;
    };
    const digits = "font-variant-numeric: tabular-nums";
    return {
      arrived: [...document.fonts].some((f) => f.family === "Inter" && f.status === "loaded"),
      weights: new Set(
        [400, 500, 550, 600, 700, 750].map((w) => width("Wide", `font-weight: ${w}`)),
      ).size,
      columns: Math.abs(width("1111", digits) - width("8888", digits)) < 0.1,
      // Names and code in a note keep their letters.
      asWritten: width("->16x16", "") === width("->16x16", "font-feature-settings: 'calt' 0"),
    };
  });
  assert.deepEqual(font, { arrived: true, weights: 6, columns: true, asWritten: true });
}
