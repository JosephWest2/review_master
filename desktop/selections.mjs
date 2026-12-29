import assert from "node:assert/strict";

const bidi = "hello שלום עולם done";
const rows = Array.from({ length: 10 }, (_, i) => `row ${i + 1}`);
const extra = [...rows.slice(0, 5), bidi, "another", ...rows.slice(5), "last"];
// A changed line gives unified view a distinct base-side starting point.
const common = rows.with(2, "changed 3");
const large = (side) =>
  Array.from({ length: 2000 }, (_, i) => `${i >= 100 && i < 1100 ? side : "row"} ${i + 1}`)
    // Two lines are wider than the pane.
    .map((line, i) => (i === 519 || i === 524 ? `${line} ${"wide ".repeat(60)}end` : line));

// Keep the labels document first when the same repository opens in the explorer.
export function selectionFiles(side) {
  const offset = Array.from({ length: 1000 }, (_, i) => `stable ${i + 1}`);
  if (side === "base")
    offset.splice(300, 0, ...Array.from({ length: 350 }, (_, i) => `removed ${i + 1}`));
  return {
    "selection-changes.txt": large(side),
    "selection-deletions.txt": side === "base" ? extra : common,
    "selection-additions.txt": side === "head" ? extra : common,
    "selection-offset.txt": offset,
  };
}

export async function browserSelections(page, { agent, review }, phase) {
  const press = (key) => page.keyboard.press(key);
  const code = page.locator(".code");
  const field = page.locator(".blurb textarea");
  async function context(action, ready) {
    const sent = page.waitForResponse((r) => {
      if (!r.url().endsWith("/owner/viewer_state") || !r.ok()) return false;
      const { selection, target } = r.request().postDataJSON().context;
      return selection && ready(selection, target);
    });
    await action();
    await sent;
    return agent("context", { review_id: review.review_id });
  }
  async function jump(side, line) {
    await press("Control+g");
    await page.getByLabel("Line side").selectOption(side);
    await page.getByLabel("Line number").fill(String(line));
    await press("Enter");
    await page.getByLabel("Line number").waitFor({ state: "detached" });
  }
  for (const layout of ["unified", "split"]) {
    for (const side of ["head", "base"]) {
      phase(`browser selections ${layout} ${side}`);
      const other = side === "head" ? "base" : "head";
      let path;
      async function open(file) {
        path = file;
        await page.goto(review.items.find((i) => i.path === path).url);
        await code.locator(".source").first().waitFor();
        if (layout === "split") {
          await press("s");
          await page.locator(".code.split .source").first().waitFor();
        }
        await code.focus();
      }
      async function check(name, expected, lines, quote, columns = null, button = false) {
        const body = `${layout} ${side} ${name}`;
        if (button) await page.getByRole("button", { name: /Comment$/ }).click();
        else await press("c");
        await field.fill(body);
        await field.press("Control+Enter");
        await field.waitFor({ state: "detached" });
        const { threads } = agent("status", { review_id: review.review_id });
        const { original } = threads.find((t) => t.comments[0].body === body);
        assert.deepEqual(original.data, { path, side: expected, lines, columns }, body);
        assert.equal(original.quote, quote, body);
      }

      // Neither copy nor a visit to the last page should be necessary.
      await open("selection-changes.txt");
      await press("z");
      await code.locator("#row-1").filter({ hasText: "row 98" }).waitFor();
      await jump(side, layout === "unified" && side === "base" ? 101 : 99);
      const all = await context(
        () => press("Control+a"),
        (s) => s.whole,
      );
      assert.deepEqual(all.selection, {
        side,
        whole: true,
        start: { line: 98, column: 1 },
        end: { line: 1103, column: 1 },
      });
      await check("collapsed", side, [98, 1103], large(side).slice(97, 1103).join("\n"));
      if (layout === "unified" && side === "head") {
        // A mark counts while a person can read some of it, not by its last pixels.
        await jump(side, 500);
        await press("Shift+ArrowDown");
        await code.evaluate((el) => {
          const { bottom } = el.querySelector(".row.active").getBoundingClientRect();
          el.scrollTop += bottom - el.getBoundingClientRect().top - 3;
        });
        await code
          .locator(".ink")
          .filter({ hasText: /^head 510$/ })
          .hover();
        await check("sliver", side, [510, 510], "head 510");
      }
      if (side === "head") {
        // Nor when all of it was scrolled away sideways, under the line numbers.
        const line = (n) => code.locator(".source").filter({ hasText: `head ${n} wide` });
        await jump(side, 522);
        await line(520).dblclick({ position: { x: 12, y: 8 } });
        await line(525).hover();
        await check("sideways, in view", side, [520, 520], "head", [1, 4]);
        await line(525).hover();
        await page.mouse.wheel(400, 0);
        await page.waitForFunction(() => {
          const [mark] = CSS.highlights.get("selection");
          const code = mark.startContainer.parentElement.closest("code");
          return mark.getBoundingClientRect().right < code.getBoundingClientRect().left;
        });
        await check("sideways", side, [525, 525], large(side)[524]);
      }

      await open(side === "base" ? "selection-deletions.txt" : "selection-additions.txt");
      const source = code.locator(".ink").filter({ hasText: bidi });
      for (const [word, column] of [
        ["עולם", 12],
        ["שלום", 7],
      ]) {
        const [x, y] = await source.evaluate((node, word) => {
          const range = document.createRange();
          const offset = node.textContent.indexOf(word);
          range.setStart(node.firstChild, offset);
          range.setEnd(node.firstChild, offset + word.length);
          const box = range.getBoundingClientRect();
          return [box.left + box.width / 2, box.top + box.height / 2];
        }, word);
        await page.mouse.dblclick(x, y);
        await check(word, side, [6, 6], word, [column, column + 3]);
      }

      if (layout === "unified") {
        // The shared row is line 8 on the selected side and 6 on the other.
        // Check the anchor delivered to the agent after each gesture.
        const at = (text, offset) =>
          code
            .locator(".ink")
            .filter({ hasText: text })
            .first()
            .evaluate((node, i) => {
              const range = document.createRange();
              range.setStart(node.firstChild, i);
              range.collapse(true);
              const box = range.getBoundingClientRect();
              return [box.left + 0.25, box.top + box.height / 2];
            }, offset);
        async function dragTo(text, offset, from = bidi) {
          await page.mouse.move(...(await at(from, 0)));
          await page.mouse.down();
          await page.mouse.move(...(await at(text, offset)), { steps: 10 });
          await page.mouse.up();
        }
        async function extendTo(text, offset) {
          await page.keyboard.down("Shift");
          await page.mouse.click(...(await at(text, offset)));
          await page.keyboard.up("Shift");
        }
        const shared = await at("row 6", 3);
        await dragTo("row 6", 3);
        await page.mouse.move(...(await at("row 6", 1)));
        await check("shared drag", side, [6, 8], `${bidi}\nanother\nrow`, [1, 3]);

        await jump(side, 6);
        await press("Shift+ArrowDown");
        await press("Shift+ArrowDown");
        await page.mouse.move(...shared);
        await check("shared keyboard", side, [6, 8], `${bidi}\nanother\nrow 6`);
        // What is marked counts, wherever the pointer went since.
        await page.mouse.move(...(await at("row 7", 3)));
        await check("outside selection", side, [6, 8], `${bidi}\nanother\nrow 6`);
        await page.mouse.move(...(await at("row 7", 3)));
        await check("button", side, [6, 8], `${bidi}\nanother\nrow 6`, null, true);
        // Without a mark a button means the line that was clicked, here beside its text.
        const [x, y] = await at("another", 7);
        await page.mouse.click(x + 40, y);
        await page.mouse.move(...(await at("row 7", 3)));
        await check("button after a click", side, [7, 7], "another", null, true);

        await dragTo(bidi, 4);
        await extendTo("row 6", 3);
        await check("shift click", side, [6, 8], `${bidi}\nanother\nrow`, [1, 3]);

        // A drag up to the first column ends with the previous newline.
        await dragTo("row 6", 0);
        await check("on newline", side, [6, 7], `${bidi}\nanother\n`, [1, 8]);

        if (side === "base") {
          // A deletion is a valid display boundary for a head selection.
          for (const [action, before] of [
            ["extend", "row 4"],
            ["shrink", "row 6"],
          ]) {
            await dragTo(before, 3, "row 4");
            const gap = await context(
              () => extendTo("another", 4),
              (s, t) => s.side === "head" && t?.text === "another",
            );
            assert.equal(gap.target.side, "base");
            assert.equal(gap.target.line, 7);
            assert.deepEqual(gap.selection, {
              side: "head",
              whole: false,
              start: { line: 4, column: 1 },
              end: { line: 6, column: 1 },
            });
            const back = await context(
              async () => page.mouse.move(...(await at("row 5", 3))),
              (_, t) => t?.text === "row 5",
            );
            assert.deepEqual(back.selection, gap.selection);
            await check(`${action} to gap`, "head", [4, 5], "row 4\nrow 5\n", [1, 6]);
          }
          const reverse = await context(
            () => dragTo("another", 4, "row 7"),
            (s, t) => s.side === "head" && t?.text === "another",
          );
          assert.deepEqual(reverse.selection, {
            side: "head",
            whole: false,
            start: { line: 6, column: 1 },
            end: { line: 7, column: 1 },
          });
        }
      }

      await jump(side, 6);
      await press("Shift+ArrowDown");
      await press("Shift+ArrowDown");
      await press("Escape");
      const active = layout === "split" ? side : "head";
      const line = active === side ? 8 : 6;
      await check("cleared", active, [line, line], "row 6");

      await jump(other, 3);
      await press("Shift+End");
      await check("past gap", other, [3, 10], common.slice(2).join("\n"));

      await jump(other, 4);
      await press("Alt+ArrowDown");
      await check("next change", side, [6, 6], bidi);
      // The button takes the side that the jump found, also after the pointer
      // has crossed other lines.
      await jump(other, 4);
      await press("Alt+ArrowDown");
      await code.locator(".ink").filter({ hasText: "row 7" }).first().hover();
      await check("button after a jump", side, [6, 6], bidi, null, true);
    }
  }
}
