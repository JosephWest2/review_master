import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// The marks in New only for removed lines: the card, opening and folding by
// pointer and keyboard, and the open lines as ordinary code.
export async function removedLines(page, { dir, git, agent, config, copied }) {
  const put = (name, lines) =>
    writeFileSync(join(dir, name), lines.map((line) => `${line}\n`).join(""));
  const some = (name, from, to) =>
    Array.from(
      { length: to - from + 1 },
      (_, i) => `const ${name}${from + i} = pick(${from + i});`,
    );
  const pick = "function pick(n) { return n; }";
  mkdirSync(dir);
  const before = [
    ...some("start", 1, 2),
    "pick(0);",
    pick,
    ...some("keep", 1, 19),
    ...some("old", 1, 15),
    ...some("keep", 20, 60),
    ...some("end", 1, 1),
  ];
  put("runs.js", before);
  put("emptied.js", some("empty", 1, 2));
  put("long.js", [...some("keep", 1, 380), ...some("old", 1, 10), ...some("keep", 381, 600)]);
  git("-C", dir, "init", "-q", "-b", "main");
  git("-C", dir, "add", ".");
  git("-C", dir, "commit", "-qm", "Before");
  put("runs.js", ["pick(0);", pick, ...some("keep", 1, 60)]);
  put("emptied.js", []);
  put("long.js", some("keep", 1, 600));
  const review = agent("submit", {
    repo: dir,
    head: "WORKTREE",
    base: "HEAD",
    mode: "non_blocking",
    items: [{ path: "runs.js" }],
  });

  const code = page.locator(".code");
  const press = (key) => page.keyboard.press(key);
  const button = (name) => page.getByRole("button", { name, exact: true });
  const row = (name) => code.locator(".row").filter({ hasText: `const ${name} =` });
  const mark = (count) => code.locator(".removed").filter({ hasText: new RegExp(`^−${count}$`) });
  const y = async (name) => (await row(name).boundingBox()).y;
  const near = (a, b, what) => assert.ok(Math.abs(a - b) < 1, `${what}: ${a} and ${b}`);
  const shown = (name) => row(name).waitFor();
  const gone = (name) => row(name).waitFor({ state: "detached" });
  await page.goto(review.url);
  await shown("keep1");
  await button("New only").click();
  await gone("old1");
  const wrapped = await code.evaluate((el) => el.classList.contains("wrap"));

  // The card lists the first lines and counts the rest.
  const card = page.locator(".removedCard");
  await mark(15).hover();
  await card.waitFor();
  assert.equal(await card.locator(".base").count(), 12);
  assert.equal(await card.locator(".number").first().textContent(), "24");
  assert.match(await card.locator(".hint").textContent(), /^3 more/);
  await row("keep10").locator(".source").hover();
  await card.waitFor({ state: "detached" });
  // It goes with its line when the code moves under a still pointer.
  await mark(15).hover();
  await card.waitFor();
  await code.evaluate((el) => {
    el.scrollTop = 3;
  });
  await card.waitFor({ state: "detached" });
  await press("Home");

  // Answers that arrive late show nothing.
  const opens = (request) =>
    request.url().endsWith("/owner/file_rows") && request.postDataJSON().expanded;
  let release;
  const hold = (route) =>
    opens(route.request())
      ? new Promise((done) => {
          release = () => done(route.continue());
        })
      : route.continue();
  async function late(ask, leave) {
    const asked = page.waitForRequest(opens);
    await ask();
    const request = await asked;
    await leave();
    const reply = page.waitForResponse((r) => r.request() === request);
    release();
    await reply;
    await page.waitForTimeout(150);
  }
  await row("keep10").locator(".source").hover();
  await page.route("**/owner/file_rows", hold);
  await late(
    () => mark(15).hover(),
    () => row("keep10").locator(".source").hover(),
  );
  assert.equal(await card.count(), 0);
  const show = button("Show 2 removed lines");
  await late(
    () => mark(15).click(),
    async () => {
      await page.locator('.file[data-path="emptied.js"]').click();
      await show.evaluate((el) => {
        window.offered = el;
      });
    },
  );
  assert.ok(await page.evaluate(() => window.offered.isConnected));
  await page.unroute("**/owner/file_rows", hold);
  await page.locator('.file[data-path="runs.js"]').click();
  await shown("keep1");

  // Open and fold with clicks at one spot, in each way of reading the file.
  async function toggle(what) {
    const [above, below] = [await y("keep19"), await y("keep20")];
    const box = await mark(15).boundingBox();
    const click = () => page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
    await click();
    await shown("old1");
    near(await y("keep19"), above, `${what}, line above the open lines`);
    near(await y("old1"), below, `${what}, first open line`);
    assert.equal(await row("old1").locator(".base .number").textContent(), "24");
    await click();
    await gone("old1");
    near(await y("keep20"), below, `${what}, folded`);
  }
  await toggle("whole file");
  await press("y");
  await page.waitForFunction(
    (was) => document.querySelector(".code").classList.contains("wrap") !== was,
    wrapped,
  );
  await toggle("other wrap");
  await page.evaluate(() => {
    document.documentElement.dataset.diffSigns = "off";
  });
  await button("Changes only").click();
  await gone("keep10");
  await toggle("changes only, signs off");
  await page.evaluate(() => {
    document.documentElement.dataset.diffSigns = "on";
  });
  await button("Whole file").click();
  await shown("keep10");

  // A name just under the rule keeps its own click.
  const name = await row("keep20").locator(".source").boundingBox();
  const letter = await row("keep20").evaluate((el) => {
    const range = document.createRange();
    range.selectNodeContents(el.querySelector(".source"));
    return range.getBoundingClientRect().width / el.querySelector(".source").textContent.length;
  });
  await page.mouse.click(name.x + 10 + 8 * letter, name.y + name.height / 3);
  await page.waitForFunction(
    () => String(CSS.highlights.get("selection")?.values().next().value) === "keep20",
  );
  assert.equal(await row("old1").count(), 0);

  // A list open at a name below the rule moves with the name.
  await press("w");
  const list = page.locator(".usagePanel");
  await list.waitFor();
  const aimed = () =>
    page.waitForFunction(() => {
      const panel = document.querySelector(".usagePanel");
      const line = [...document.querySelectorAll(".code .row")]
        .find((el) => el.textContent.includes("const keep20 ="))
        ?.getBoundingClientRect();
      if (panel.dataset.arrow !== "left" || !line) return;
      const tip =
        panel.getBoundingClientRect().top + parseFloat(panel.style.getPropertyValue("--tip"));
      return tip > line.top && tip < line.bottom;
    });
  await aimed();
  await mark(15).click();
  await shown("old1");
  await aimed();
  await press("Escape");
  await list.waitFor({ state: "detached" });

  // Pointing at an open mark shows no card.
  await row("keep10").locator(".source").hover();
  await mark(15).hover();
  await page.waitForTimeout(300);
  assert.equal(await card.count(), 0);

  // What is open stays open in other layouts and while scrolling.
  await button("Split").click();
  await code.locator(".base .source").first().waitFor();
  await button("New only").click();
  await shown("old1");
  await press("End");
  await shown("keep60");
  await press("Home");
  await shown("old1");

  // Open lines are code: copy, find and comment.
  await row("old2")
    .locator(".source")
    .click({ position: { x: 11, y: 5 } });
  await press("Shift+ArrowDown");
  await copied("const old2 = pick(2);\nconst old3 = pick(3);\n");
  await press("Control+f");
  // One match in new lines, one in open lines and one in folded lines.
  await page.getByLabel("Search in the file").fill("(2);");
  await page
    .locator(".findBar")
    .getByText(/^\d \/ 2$/)
    .waitFor();
  await press("Escape");
  await row("old3").locator(".source").hover();
  await press("c");
  await page.locator(".blurbTitle").filter({ hasText: "base line 26" }).waitFor();
  const field = page.locator(".blurb textarea");
  await field.fill("Why did this go?");
  await field.press("Control+Enter");
  await field.waitFor({ state: "detached" });
  await row("old3").locator(".marker.comment").waitFor();

  // A reference copied from the Peek of an old name has its text too.
  const old = row("old4").locator(".source");
  await old.hover({ position: { x: 10 + 14 * letter, y: 8 } });
  await press("v");
  await page.locator(".peek[data-side=base] .excerpt code").filter({ hasText: pick }).hover();
  const commit = git("-C", dir, "rev-parse", "HEAD");
  config("set", "viewer.reference_format=with_text");
  await copied(`${join(dir, "runs.js")}:4 @ ${commit}\n${pick}`, "l");
  config("unset", "viewer.reference_format");
  await press("Escape");
  await page.locator(".peek").waitFor({ state: "detached" });

  // Folding from inside a run that starts above the screen puts the next
  // line where the reader was.
  await code.evaluate((el) => {
    const line = parseFloat(getComputedStyle(el).lineHeight);
    el.scrollTop = 24 * line;
  });
  await row("old8").locator(".source").click();
  const inside = await y("old8");
  await press("Shift+U");
  await gone("old8");
  near(await y("keep20"), inside, "folded from inside");

  // The keyboard reaches the same action, and stays on the mark.
  await press("Home");
  const line = await y("keep19");
  const active = (name) => code.locator(".row.active").filter({ hasText: `const ${name} =` });
  await row("keep20").locator(".source").click();
  assert.match(
    await row("keep20").getAttribute("aria-label"),
    /15 lines removed.*Shift\+U to show/,
  );
  await page.mouse.move(0, 0);
  await press("Shift+U");
  await active("old1").waitFor();
  near(await y("keep19"), line, "opened with a key");
  assert.match(await row("old1").getAttribute("aria-label"), /Shift\+U to fold/);
  await press("Shift+U");
  await active("keep20").waitFor();
  assert.equal(await row("old1").count(), 0);

  // It acts on the line under the pointer, and never on one off the screen.
  await mark(2).hover();
  await press("Shift+U");
  await shown("start1");
  assert.equal(await row("old1").count(), 0);
  await press("Shift+U");
  await gone("start1");
  await row("keep20").locator(".source").click();
  await code.evaluate((el) => {
    el.scrollTop = el.scrollHeight;
  });
  await press("Shift+U");
  await page.waitForTimeout(150);
  await press("Home");
  await shown("keep19");
  assert.equal(await row("old1").count(), 0);

  // Runs at both ends of the file.
  await mark(2).click();
  await shown("start1");
  assert.equal(await code.evaluate((el) => el.scrollTop), 0);
  await code.locator("#row-0").filter({ hasText: "start1" }).waitFor();
  await press("End");
  await mark(1).click();
  await press("End");
  await shown("end1");

  // Copying across two open runs includes the lines between them.
  await press("Home");
  await row("start2")
    .locator(".source")
    .click({ position: { x: 11, y: 5 } });
  await code.evaluate((el) => {
    el.scrollTop = el.scrollHeight;
  });
  await row("end1")
    .locator(".source")
    .click({ position: { x: 11, y: 5 }, modifiers: ["Shift"] });
  const between = before.slice(1, before.indexOf("const end1 = pick(1);"));
  await copied(`${between.join("\n")}\n`);

  // Another file folds them. A file with no lines left opens the same way.
  await page.locator('.file[data-path="emptied.js"]').click();
  await show.click();
  await shown("empty2");
  await press("Shift+U");
  await show.waitFor();
  assert.ok(await show.evaluate((el) => el === document.activeElement));
  await page.locator('.file[data-path="runs.js"]').click();
  await shown("keep1");
  assert.equal(await code.locator(".base").count(), 0);

  // The code stays on screen in every frame while more of it loads.
  await page.locator('.file[data-path="long.js"]').click();
  await shown("keep1");
  await code.evaluate((el) => {
    el.scrollTop = 370 * parseFloat(getComputedStyle(el).lineHeight);
  });
  await mark(10).waitFor();
  const blank = await mark(10).evaluate(
    (el) =>
      new Promise((done) => {
        el.click();
        let frames = 0;
        const step = () => {
          const text = document.querySelector(".code").textContent;
          if (!text.includes("const keep380 =")) frames++;
          if (text.includes("const old10 =")) done(frames);
          else requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      }),
  );
  assert.equal(blank, 0);
  if ((await code.evaluate((el) => el.classList.contains("wrap"))) !== wrapped) await press("y");
}
