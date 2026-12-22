import assert from "node:assert/strict";

export async function resizePanes(page, review) {
  async function open() {
    await page.goto(review.items[0].url);
    await page.locator(".code .row").first().waitFor();
    await page.getByRole("button", { name: "Split", exact: true }).click();
    await page.locator(".code.split .row").first().waitFor();
  }
  await open();
  const saved = [];
  for (const [name, selector, other, axis] of [
    ["Side panel width", "aside", "main", "width"],
    ["Reading list height", ".reading", ".files", "height"],
    ["Left diff width", ".split .cell:first-child", ".split .cell:last-child", "width"],
  ]) {
    const edge = page.getByRole("separator", { name });
    const measure = async (target = selector) =>
      (await page.locator(target).first().boundingBox())[axis];
    const across = axis === "width";
    async function change(action) {
      const response = page.waitForResponse("**/owner/change_settings");
      await action();
      assert.ok((await response).ok());
    }
    async function drag(delta) {
      const box = await edge.boundingBox();
      const x = box.x + box.width / 2;
      const y = box.y + box.height / 2;
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x + (across ? delta : 0), y + (across ? 0 : delta), { steps: 4 });
      const guide = await edge.boundingBox();
      const offset = across ? guide.x - box.x : guide.y - box.y;
      assert.equal(Math.sign(offset), Math.sign(delta), name);
      await change(() => page.mouse.up());
    }
    const initial = await measure();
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
      assert.ok((await measure()) > 50, name);
      await drag(2000);
      assert.ok((await measure(other)) > 50, name);
      await change(() => edge.dblclick());
      assert.ok(Math.abs((await measure()) - initial) < 1, name);
    });
  }
  await open();
  // Restore the split before changing the space available to the code.
  for (const check of saved.reverse()) await check();
}
