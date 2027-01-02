import assert from "node:assert/strict";
import { setLayout } from "./responses.mjs";

// The code and the lists are on cards. Their gaps, the bars and the corners of the window
// take the pointer as the edges did before.
async function cards(page, config) {
  const found = await page.evaluate(() => {
    const box = (name) => document.querySelector(name).getBoundingClientRect();
    const [list, files, main] = [".reading", ".files", "main"].map(box);
    const at = (x, y, name) => !!document.elementFromPoint(x, y)?.closest(name);
    const middle = (from, to) => (from + to) / 2;
    const picker = box(".toolbar .selector");
    return {
      gaps: [list.left, files.top - list.bottom, main.left - files.right, innerWidth - main.right],
      // Eight pixels, which is no less than before.
      handles: [1, 7].every(
        (by) =>
          at(box(".panelEdge").left + by, middle(main.top, main.bottom), ".panelEdge") &&
          at(middle(list.left, list.right), box(".listEdge").top + by, ".listEdge"),
      ),
      corners:
        at(0, 0, ".panelButton") &&
        at(0, innerHeight - 1, "footer button") &&
        at(innerWidth - 1, innerHeight - 1, "footer button"),
      picker: [picker.top + 1, picker.bottom - 1].every((y) =>
        at(middle(picker.left, picker.right), y, ".selector"),
      ),
      // A row has round ends. The handle of the panel is over the last pixels.
      file: [
        [2, 0.5],
        [-4, 0.5],
        [2, -0.5],
        [-4, -0.5],
      ].every(([x, y]) => {
        const row = box(".file");
        const [side, end] = [x > 0 ? row.left : row.right, y > 0 ? row.top : row.bottom];
        return at(side + x, end + y, ".file");
      }),
      // These lie on the glow, where a blue could not be read.
      neutral: [".brand", ".indexSource"].every(
        (name) =>
          getComputedStyle(document.querySelector(name)).color ===
          getComputedStyle(document.querySelector("footer")).color,
      ),
    };
  });
  assert.deepEqual(found, {
    gaps: [7, 7, 7, 7],
    handles: true,
    corners: true,
    picker: true,
    file: true,
    neutral: true,
  });
  // Over the code in a narrow window, the lists are still on cards.
  const usual = page.viewportSize();
  await page.setViewportSize({ width: 760, height: 700 });
  await page.keyboard.press("[");
  await page.locator("aside").waitFor();
  const behind = await page
    .locator(".files")
    .evaluate((el) => getComputedStyle(el).backgroundColor);
  assert.equal(behind, "rgba(0, 0, 0, 0)");
  await page.keyboard.press("[");
  await page.setViewportSize(usual);
  await page.locator("aside").waitFor();
  // What is painted at the top left is another for each value.
  const seen = [];
  for (const value of ["Scheme", "rgb(120 20 20)", "Off"]) {
    config("set", `viewer.glow=${value}`);
    const glow = await page.waitForFunction((seen) => {
      const { backgroundImage } = getComputedStyle(document.querySelector(".app"));
      return !seen.includes(backgroundImage) && backgroundImage;
    }, seen);
    seen.push(await glow.jsonValue());
  }
  config("unset", "viewer.glow");
  // A page on which the text could not be read is only behind the code.
  const papers = () =>
    page.evaluate(() => [
      getComputedStyle(document.querySelector(".files"), "::before").backgroundColor,
      ...["main", ".app", ".canvas"].map(
        (name) => getComputedStyle(document.querySelector(name)).backgroundColor,
      ),
      getComputedStyle(document.documentElement).backgroundColor,
    ]);
  const before = await papers();
  config("set", "viewer.colors.background=#f3ead2");
  await page.waitForFunction(
    () =>
      getComputedStyle(document.querySelector(".canvas")).backgroundColor === "rgb(243, 234, 210)",
  );
  assert.deepEqual(await papers(), before.with(3, "rgb(243, 234, 210)"));
  config("unset", "viewer.colors.background");
  // The bar between two panes, and the two marks of the top bar, have the scheme's accent
  // and its warning colour until each has one of its own.
  await page.locator(".panelEdge").hover();
  const marks = (names) =>
    page.evaluate((names) => {
      const top = document.querySelector(".top");
      const [badge, gear] = [document.createElement("i"), document.createElement("i")];
      badge.className = "badge";
      gear.className = "settingsButton warning";
      top.append(badge, gear);
      const css = getComputedStyle(document.documentElement);
      const now = [
        getComputedStyle(document.querySelector(".panelEdge")).backgroundImage,
        getComputedStyle(badge).color,
        getComputedStyle(gear).color,
      ];
      const wanted = names.map((name) => {
        gear.style.color = name.startsWith("--") ? css.getPropertyValue(name) : name;
        return getComputedStyle(gear).color;
      });
      badge.remove();
      gear.remove();
      return now[0].includes(wanted[0]) && now[1] === wanted[1] && now[2] === wanted[2];
    }, names);
  config("set", "viewer.color_scheme=Dracula");
  await page.waitForFunction(() => document.documentElement.dataset.theme === "Dracula");
  assert.ok(await marks(["--stock-blue", "--amber", "--amber"]), "marks without the scheme");
  const own = ["resize_bar=#00aa11", "blocking=#00aa22", "settings_warning=#00aa33"];
  config("set", ...own.map((value) => `viewer.colors.${value}`));
  await page.waitForFunction(() =>
    getComputedStyle(document.documentElement).getPropertyValue("--gear").startsWith("#00aa33"),
  );
  assert.ok(await marks(["#00aa11", "#00aa22", "#00aa33"]), "marks without their own colours");
  config("unset", "viewer.color_scheme");
  for (const value of own) config("unset", `viewer.colors.${value.split("=")[0]}`);
}

export async function resizePanes(page, review, config) {
  async function open() {
    await page.goto(review.items[0].url);
    await page.locator(".code .row").first().waitFor();
    await setLayout(page, "Split");
    await page.locator(".code.split .row").first().waitFor();
  }
  await open();
  await cards(page, config);
  // The handle of the list leaves the whole bar below it to its button, and the
  // list above it to its rows. In the narrowest panel a long count leaves the
  // title whole, and the largest size leaves it beside its arrow.
  const heading = await page.locator(".files .heading").evaluate((bar) => {
    const { left, top } = bar.getBoundingClientRect();
    const rows = document.querySelector(".reading .items").getBoundingClientRect();
    const handle = document.querySelector(".listEdge").getBoundingClientRect();
    return (
      bar.contains(document.elementFromPoint(left + 40, top + 1)) && rows.bottom <= handle.top + 0.1
    );
  });
  assert.ok(heading, "the list's handle covers the bar below it or the rows above it");
  const cut = await page.locator(".reading .heading").evaluate((bar) => {
    const panel = document.querySelector("aside");
    const [title, count] = [bar.querySelector(".cut"), bar.querySelector(".progress span")];
    const text = count.textContent;
    panel.style.width = "200px";
    count.textContent = "1234/5678 read";
    const box = bar.getBoundingClientRect();
    const inside = [title, count].every((el) => {
      const { top, bottom } = el.getBoundingClientRect();
      return top >= box.top && bottom <= box.bottom;
    });
    const cut = !inside || title.scrollWidth > title.clientWidth;
    const root = document.documentElement;
    root.style.setProperty("--interface-scale", "1.5");
    const [arrow, name] = [bar.querySelector("svg"), title].map((el) => el.getBoundingClientRect());
    // The icons beside it grow with the text.
    const icons = [
      ...document.querySelectorAll('aside :is([data-icon="eye"], [data-icon="filter"])'),
    ];
    const small = icons.length < 2 || icons.some((el) => el.getBoundingClientRect().width < 24);
    root.style.removeProperty("--interface-scale");
    count.textContent = text;
    panel.style.width = "";
    return cut || small || (arrow.top + arrow.bottom) / 2 < name.top;
  });
  assert.ok(!cut, "the title is cut off or below its arrow, or the icons stay small");
  const saved = [];
  for (const [name, selector, other, axis] of [
    ["Side panel width", "aside", "main", "width"],
    ["Reading list height", ".reading", ".files", "height"],
    ["Left diff width", ".split .cell:first-child", ".split .cell:last-child", "width"],
  ]) {
    const edge = page.getByRole("separator", { name });
    // A resize replaces virtual rows. Find and measure the current cell in
    // one browser task so the row cannot detach between the two operations.
    async function measure(target = selector) {
      const size = await page.waitForFunction(
        ([target, axis]) => document.querySelector(target)?.getBoundingClientRect()[axis],
        [target, axis],
      );
      return size.jsonValue();
    }
    const across = axis === "width";
    async function change(action) {
      const response = page.waitForResponse("**/owner/change_settings");
      await action();
      assert.ok((await response).ok());
    }
    async function drag(delta, handle = edge, blocked = false) {
      const box = await handle.boundingBox();
      const x = box.x + box.width / 2;
      const y = box.y + box.height / 2;
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x + (across ? delta : 0), y + (across ? 0 : delta), { steps: 4 });
      const guide = await handle.boundingBox();
      const offset = across ? guide.x - box.x : guide.y - box.y;
      if (blocked) {
        await page.mouse.up();
        assert.ok(Math.abs(offset) < 0.1, String(offset));
        return;
      }
      assert.equal(Math.sign(offset), Math.sign(delta), name);
      await change(() => page.mouse.up());
      const { x: left, y: top } = await handle.boundingBox();
      assert.deepEqual([left, top], [guide.x, guide.y], `${name} jumped on release`);
    }
    const initial = await measure();
    const box = await edge.boundingBox();
    const x = box.x + box.width / 2;
    const y = box.y + box.height / 2;
    await page.mouse.move(x, y);
    await page.mouse.down();
    // The edge is under the pointer in the frame after each pixel.
    for (let by = 1; by <= 12; by++) {
      await page.mouse.move(x + (across ? by : 0), y + (across ? 0 : by));
      await page.evaluate(() => new Promise(requestAnimationFrame));
      const at = await edge.boundingBox();
      const offset = across ? at.x - box.x : at.y - box.y;
      assert.ok(Math.abs(offset - by) < 0.6, `${name}: ${offset} after ${by}`);
    }
    await page.mouse.move(x + (across ? 45 : 0), y + (across ? 0 : 45));
    await page.waitForFunction(
      ([target, axis, start]) =>
        document.querySelector(target).getBoundingClientRect()[axis] > start + 30,
      [selector, axis, initial],
    );
    // A key during capture must not commit the preview before Escape.
    await edge.press(across ? "ArrowRight" : "ArrowDown");
    await page.keyboard.press("Escape");
    await page.mouse.up();
    assert.equal(await measure(), initial, name);
    await drag(90);
    const moved = await measure();
    assert.ok(Math.abs(moved - initial - 90) < 10, name);
    await change(() => edge.press(across ? "ArrowLeft" : "ArrowUp"));
    const resized = await measure();
    assert.ok(resized < moved, name);
    saved.push(async () => {
      await page.waitForFunction(
        ([selector, axis, size]) =>
          Math.abs(document.querySelector(selector)?.getBoundingClientRect()[axis] - size) < 1,
        [selector, axis, resized],
      );
      await drag(-2000);
      const minimum = await edge.getAttribute("aria-valuenow");
      assert.ok((await measure()) > 50, name);
      if (across) assert.equal(minimum, selector === "aside" ? "200" : "20");
      await edge.press(across ? "ArrowLeft" : "ArrowUp");
      assert.equal(await edge.getAttribute("aria-valuenow"), minimum);
      await drag(2000);
      assert.ok((await measure(other)) > 50, name);
      if (selector === "aside") {
        // With the widest panel the cell can be wider than 50px yet hold only gutters.
        const viewport = page.viewportSize();
        const split = page.getByRole("separator", { name: "Left diff width" });
        const usable = async () => {
          const widths = await page.locator(".code.split").evaluate((code) =>
            Array.from(code.querySelectorAll(".row:first-child .source"), (cell) => {
              const style = getComputedStyle(cell);
              return (
                cell.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight)
              );
            }),
          );
          assert.equal(widths.length, 2);
          assert.ok(Math.min(...widths) >= 55, widths.join(", "));
        };
        // At either extreme a narrower window clamps the displayed sizes.
        // An outward step or a click must leave both preferences intact.
        await change(() => edge.dblclick());
        for (const direction of [-1, 1]) {
          await drag(direction * 2000, split);
          const wide = await measure(".split .cell:first-child");
          const preference = direction < 0 ? "20" : "80";
          assert.equal(await split.getAttribute("aria-valuenow"), preference);
          await drag(2000);
          const panel = await measure();
          await page.setViewportSize({ width: 1024, height: 720 });
          await usable();
          await split.press(direction < 0 ? "ArrowLeft" : "ArrowRight");
          await split.click();
          await drag(direction * 2000, split, true);
          assert.equal(await split.getAttribute("aria-valuenow"), preference);
          await edge.press("ArrowRight");
          await drag(2000, edge, true);
          await page.setViewportSize(viewport);
          assert.equal(await measure(), panel);
          await change(() => edge.dblclick());
          assert.ok(Math.abs((await measure(".split .cell:first-child")) - wide) < 1);
        }
        // With some room to move, the saved limits track the gutter width.
        await drag(2000);
        await drag(-2000, split);
        const min = Number(await split.getAttribute("aria-valuenow"));
        assert.ok(min > 20 && min < 50);
        await usable();
        await drag(2000, split);
        const max = Number(await split.getAttribute("aria-valuenow"));
        assert.ok(Math.abs(max + min - 100) < 0.02, `${min} and ${max}`);
        await usable();
        await change(() => split.dblclick());
        await page.setViewportSize(viewport);
      }
      await change(() => edge.dblclick());
      const reset = await measure();
      assert.ok(Math.abs(reset - initial) < 1, `${name}: ${reset} after the reset, not ${initial}`);
    });
  }
  await open();
  // Restore the split before changing the space available to the code.
  for (const check of saved.reverse()) await check();
}
