import assert from "node:assert/strict";
import { change, changeAndRead } from "./installation.mjs";
import { frames, moveToName, point, setupPins } from "./navigation.mjs";

// The keys that close, scroll and step go to what the pointer rests on, or to what
// was opened or used last.
export async function closesWhatIsPointedAt(page, review, window) {
  const original = window ? await window.evaluate((w) => w.getContentSize()) : page.viewportSize();
  const { file, panels: list, pin, press, resize } = await setupPins(page, review, window);
  const summary = page.getByRole("region", { name: "Review summary" });
  const pane = page.locator(".secondPane");
  const box = page.locator(".blurb");
  const field = box.locator("textarea");
  const button = page.getByRole("button", { name: "Summary" });
  const gone = (what) => what.waitFor({ state: "hidden" });
  const active = (what) => what.and(page.locator("[data-foremost]")).waitFor();
  const on = async (what) => {
    // The other one can lie over its middle.
    const { x, y, height } = await what.boundingBox();
    await page.mouse.move(x + 12, y + height - 12, { steps: 3 });
  };
  const both = async () => {
    await pin("items.deduct", "deduct", "g");
    await button.click();
    await active(summary);
  };
  try {
    // A list of definitions, and then Summary from the top right. Either can go first.
    await both();
    await on(list);
    await active(list);
    await press("q");
    await gone(list);
    assert.ok(await summary.isVisible());
    await press("Escape");
    await gone(summary);

    await both();
    await on(list);
    await active(list);
    await on(summary);
    await active(summary);
    // On the way to the code, and on it, that stays.
    const code = await file.boundingBox();
    await page.mouse.move(code.x + 90, code.y + code.height - 40, { steps: 3 });
    await press("q");
    await gone(summary);
    await press("q");
    await gone(list);

    // The pointer crosses the list on its way, which takes less than this.
    await changeAndRead(page, { "viewer.rest_ms": 2000 });
    await both();
    await on(list);
    await page.mouse.move(8, 8, { steps: 3 });
    await press("q");
    await gone(summary);
    assert.equal(await list.count(), 1);
    await changeAndRead(page, { "viewer.rest_ms": 50 });
    await press("q");
    await gone(list);

    // Summary opens under a pointer that is still, and what opens after it goes first.
    await button.click();
    const place = await summary.boundingBox();
    await press("q");
    await gone(summary);
    await page.mouse.move(place.x + place.width / 2, place.y + 60);
    await press("i");
    await summary.waitFor();
    await press("t");
    const menu = page.locator(".feedbackMenu");
    await active(menu);
    await frames(page);
    await press("q");
    await gone(menu);
    await press("q");
    await gone(summary);

    // With the keys alone, each press closes what was opened last until nothing is open.
    await page.mouse.click(...(await point(page, "lineTotal(12)", "lineTotal")));
    await page.mouse.move(8, 8);
    await press("v");
    await pane.waitFor();
    await press("w");
    await list.locator(".results button").first().waitFor();
    await press("i");
    for (const what of [summary, list, pane]) {
      await what.waitFor();
      await press("q");
      await gone(what);
    }
    await press("q");
    assert.ok(await file.evaluate((el) => el === document.activeElement));
    // It also ends the choice of the name, which g would go by.
    await press("Escape");

    // Text that is being written keeps the keys, wherever the pointer rests.
    await pin("lineTotal(12)", "lineTotal");
    await moveToName(page, "salesTax(net);", "salesTax", "head");
    await press("c");
    await field.fill("Why");
    await on(list);
    await press("q");
    assert.equal(await field.inputValue(), "Whyq");
    await press("Escape");
    await gone(box);
    assert.equal(await list.count(), 1);
    await file.locator(".marker.draft").click();
    assert.equal(await field.inputValue(), "Whyq");
    await field.fill("");
    await press("Escape");
    await gone(box);
    await press("Escape");
    await gone(list);

    // Keys that scroll and step go to the active one too.
    await both();
    await resize(1440, 280);
    await press("PageDown");
    await page.waitForFunction(() => document.querySelector(".summary .contents").scrollTop > 0);
    await resize(1440, 900);
    await on(list);
    await active(list);
    await press("ArrowDown");
    await list.locator(".chosen").waitFor();

    // The other choice goes by what was opened last alone.
    await changeAndRead(page, { "viewer.close_first": "newest" });
    await press("q");
    await gone(summary);
    await press("q");
    await gone(list);
  } finally {
    await change(page, "viewer.close_first", "pointed");
    await change(page, "viewer.rest_ms", 150);
    await resize(...(window ? original : [original.width, original.height]));
  }
}
