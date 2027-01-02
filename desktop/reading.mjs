import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { change, changeAndRead } from "./installation.mjs";
import { frames } from "./navigation.mjs";
import { news, openRevision, setLayout, since, whole as wholeReview } from "./responses.mjs";

const paragraph =
  "The scale is read before the total is written, so that the evening count includes the last basket. ".repeat(
    5,
  );
const long = [
  paragraph,
  "| Caller | Now |\n| --- | --- |\n| basket | reads the scale |\n| store | reads the scale |",
  "```mermaid\nflowchart LR\n  A[Pick] --> B[Weigh]\n```",
  paragraph,
  "The last line of the note.",
].join("\n\n");

// No step passes over a removed line that was not on screen, also when lines wrap.
async function stepsOverRemoved(page, { git, commit, repo }) {
  const words = (name, lines, count) =>
    Array.from({ length: lines }, (_, i) => `${name} ${i + 1} ${"word ".repeat(count)}`);
  const blocks = [
    [words("old", 12, 90), words("new", 3, 90)],
    [words("old", 26, 1), words("new", 1, 1500)],
  ];
  const save = (side) => {
    for (const [i, block] of blocks.entries()) {
      const lines = [words("top", 60, 1), block[side], words("end", 60, 1)].flat();
      writeFileSync(join(repo, `wide${i}.txt`), `${lines.join("\n")}\n`);
    }
    commit();
  };
  git("switch", "-qc", "narrow", "main");
  save(0);
  git("switch", "-qc", "wide");
  save(1);
  const id = await page.evaluate(async (repo) => {
    const { owner } = await import("/session.js");
    const reply = await owner("explore", { repo, at: "wide", compare: "narrow" });
    return (await reply.json()).exploration_id;
  }, repo);
  await page.goto(new URL(`/#explore=${id}`, page.url()).href);
  await page.reload();
  const code = page.locator(".code");
  await code.locator(".source").first().waitFor();
  await page.keyboard.press("y");
  await page.locator(".code.wrap .source").first().waitFor();
  for (const [i, [old]] of blocks.entries()) {
    await page.locator(`.file[data-path="wide${i}.txt"]`).click();
    await page.locator(`.code[aria-label="wide${i}.txt"] .source`).first().waitFor();
    await code.focus();
    // From the top again, the heights of the wrapped lines are known.
    for (const visit of ["first", "second"]) {
      await page.keyboard.press("Home");
      await code.locator(".row.active").getByText("top 1 ").waitFor();
      let seen = 0;
      for (let at = "top"; at !== "new"; ) {
        const row = await code.getAttribute("aria-activedescendant");
        await page.keyboard.press("Alt+ArrowDown");
        await page.waitForFunction((row) => {
          const now = document.querySelector(".code").getAttribute("aria-activedescendant");
          return now && now !== row;
        }, row);
        const shown = await code.evaluate((el) => {
          const { top, bottom } = el.getBoundingClientRect();
          const rows = [...el.querySelectorAll(".row")].filter((row) => {
            const box = row.getBoundingClientRect();
            return box.top >= top - 2 && box.bottom <= bottom + 2;
          });
          const text = (row) => row.querySelector(".source").textContent;
          return {
            at: text(el.querySelector(".row.active")).split(" ")[0],
            old: rows.map((row) => Number(/^old (\d+)/.exec(text(row))?.[1])).filter(Boolean),
          };
        });
        assert.ok(shown.old.length && shown.old[0] <= seen + 1, `${shown.old} after ${seen}`);
        seen = Math.max(seen, shown.old.at(-1));
        at = shown.at;
      }
      assert.equal(seen, old.length, `wide${i}.txt, ${visit} visit`);
    }
  }
  await page.keyboard.press("y");
  await page.locator(".code:not(.wrap) .source").first().waitFor();
  git("switch", "-q", "change");
}

// The buttons after "rvw" take the pointer over the height of the bar, and up to what
// stands before them.
async function fillsBar(page) {
  const gaps = await page.locator(".top").evaluate((bar) => {
    const box = (el) => el.getBoundingClientRect();
    const { top, bottom, right } = box(bar.querySelector(".brand"));
    let end = right;
    return [...bar.querySelectorAll(".badge, .standing > button")].flatMap((el) => {
      const own = box(el);
      const gaps = [own.top - top, bottom - own.bottom, own.left - end];
      end = own.right;
      return el.matches("button") ? gaps : [];
    });
  });
  assert.ok(gaps.length && gaps.every((gap) => Math.abs(gap) < 1), `gaps of ${gaps} px`);
}

// What a person does with a review from an agent: read its notes beside the code,
// answer it, and see what the next revision changed.
// The bar says what is on screen, also while a newer revision waits, and leads back to
// the revision as it was sent. `answered` has an answer to the first of its three
// revisions, and `open` has none.
async function olderRevisions(page, agent, answered, open) {
  const button = (name) => page.getByRole("button", { name, exact: true });
  const bar = async (...names) => {
    await button(names.at(-1)).waitFor();
    const all = page.locator(".standing button");
    assert.deepEqual(await all.evaluateAll((els) => els.map((el) => el.ariaLabel)), names);
    await fillsBar(page);
    await filled();
  };
  // Its colour does not say that each can be clicked.
  const filled = async () => {
    const plain = await page.locator(".standing button").evaluateAll((els) =>
      els.filter((el) => {
        const link = el.querySelector(".link");
        const { backgroundColor } = getComputedStyle(link?.offsetWidth ? link : el);
        return backgroundColor === "rgba(0, 0, 0, 0)";
      }),
    );
    assert.equal(plain.length, 0, "a way out has no fill");
  };
  const footer = () => page.locator("footer").textContent();
  const summary = page.locator(".revisions");
  // "Since" is since the answer, and without one since the revision before.
  await button("Summary").click();
  await summary.getByText("What changed since revision 1", { exact: true }).click();
  await bar("What changed since revision 1 · Back to the whole review");
  const changedBase = page.getByText("The submitted base also changed.");
  assert.equal(await changedBase.count(), 0);
  agent("revise", { review_id: answered, head: "second", base: "change" });
  await bar("What changed from revision 1 to 3 · Back to revision 3", "Open the new version");
  // In a narrow window both are still there, and in the window.
  await page.setViewportSize({ width: 700, height: 720 });
  for (const el of await page.locator(".standing button").all()) {
    const inside = await el.evaluate((el) => {
      const [own, bar] = [el, el.parentElement].map((e) => e.getBoundingClientRect());
      return own.width > 20 && own.right <= bar.right + 1;
    });
    assert.ok(inside, "a way out of the comparison is cut off");
  }
  await fillsBar(page);
  await filled();
  await page.setViewportSize({ width: 1280, height: 720 });
  await button("What changed from revision 1 to 3 · Back to revision 3").click();
  await bar("The agent has sent changes · Open the new version");
  await news(page).click();
  await news(page).waitFor({ state: "detached" });
  // Revisions 1 and 3 have the same base. That of 4 is another.
  await since(page, 1);
  await changedBase.waitFor();
  await openRevision(page, 2);
  await bar("Revision 2 of 4 · Back to the newest");
  await since(page, 1);
  await bar("What changed from revision 1 to 2 · Back to revision 2", "Back to the newest");
  assert.equal(await changedBase.count(), 0);

  // Another commit is no revision.
  await openRevision(page, 1);
  await bar("Revision 1 of 4 · Back to the newest");
  assert.match(await footer(), /Revision 1/);
  await button("At").click();
  await page.locator(".picker input").fill("second");
  await page.locator(".picker input").press("Enter");
  await bar("Another comparison · Back to revision 1", "Back to the newest");
  assert.doesNotMatch(await footer(), /Revision/);
  await button("Summary").click();
  await summary.locator("summary").click();
  await button("Open revision 1").waitFor();
  assert.doesNotMatch(await summary.textContent(), /On screen/);
  await page.keyboard.press("Escape");
  await button("Another comparison · Back to revision 1").click();
  await bar("Revision 1 of 4 · Back to the newest");
  await page.locator(".code").press("d");
  await bar("No comparison · Back to revision 1", "Back to the newest");
  // Summary leads back to it too, and to the newest.
  await openRevision(page, 1);
  await bar("Revision 1 of 4 · Back to the newest");
  await button("Revision 1 of 4 · Back to the newest").click();
  await page.locator(".standing button").waitFor({ state: "detached" });

  agent("revise", { review_id: open, head: "second" });
  const { url } = agent("revise", { review_id: open, head: "change" });
  await page.goto(url);
  await button("Summary").click();
  await summary.getByText("What changed since revision 2", { exact: true }).waitFor();
  await page.keyboard.press("Escape");
  agent("withdraw", { review_id: open });
}

export async function readReview(page, root, env, rvw) {
  const repo = join(root, "harvest");
  const options = { cwd: repo, env: { ...env, RVW_SESSION: "harvest" }, encoding: "utf8" };
  const git = (...args) => execFileSync("git", args, options);
  const agent = (op, body) => {
    const input = JSON.stringify(body);
    const args = [op, "--json", "--input", "-"];
    const { error, status, stdout, stderr } = spawnSync(rvw, args, { ...options, input });
    assert.equal(status, 0, error ?? `rvw ${op} said: ${stdout}${stderr}`);
    return JSON.parse(stdout);
  };
  const commit = () => {
    const who = ["-c", "user.name=Example", "-c", "user.email=test@example.invalid"];
    git("add", ".");
    git(...who, "commit", "-qm", "Harvest");
  };
  const put = (path, changed) => {
    const lines = Array.from({ length: 120 }, (_, i) => `line ${i + 1}`);
    if (changed) lines[89] = changed;
    writeFileSync(join(repo, path), `${lines.join("\n")}\n`);
  };
  for (const folder of [".cargo", "attic", "basket", "store"])
    mkdirSync(join(repo, folder), { recursive: true });
  git("init", "-q", "-b", "main");
  for (const path of [".cargo/audit.txt", "basket/count.txt", "count.txt", "store/count.txt"])
    put(path);
  writeFileSync(join(repo, "attic/weigh.txt"), "Weigh each basket twice.\n");
  const link = join(repo, "today");
  symlinkSync("count.txt", link);
  commit();
  git("switch", "-qc", "change");
  for (const path of ["basket/count.txt", "store/count.txt"]) put(path, "measured");
  unlinkSync(link);
  symlinkSync("store/count.txt", link);
  commit();
  // Another version replaces a short and a long block in a third file.
  git("switch", "-qc", "second");
  const block = (word, first, length) =>
    Array.from({ length }, (_, i) => `${word} ${i + first}`).join("\n");
  const audit = join(repo, ".cargo/audit.txt");
  let lines = readFileSync(audit, "utf8");
  for (const at of [
    [20, 22],
    [60, 12],
  ])
    lines = lines.replace(block("line", ...at), block("fresh", ...at));
  writeFileSync(audit, lines);
  commit();
  // In another one the last changed file had a name before all others.
  git("switch", "-qc", "moved", "main");
  for (const path of ["basket/count.txt", "count.txt", "store/count.txt"]) put(path, "measured");
  mkdirSync(join(repo, "yard"));
  git("mv", "attic/weigh.txt", "yard/weigh.txt");
  commit();
  git("switch", "-q", "change");
  const submit = (title, items) =>
    agent("submit", {
      ...{ repo, base: "main", head: "change", title, items, mode: "blocking" },
      summary: "Reads the scale.",
      options: [
        { id: "ship", label: "Approve" },
        { id: "changes", label: "Request changes" },
      ],
    });
  const button = (name) => page.getByRole("button", { name, exact: true });
  const notices = page.locator(".messages > div");
  const size = page.viewportSize();
  await page.setViewportSize({ width: 1280, height: 720 });

  // The notice of a new review goes when that was opened another way.
  const review = submit("Weigh the harvest", [
    { path: "basket/count.txt", note: "One line." },
    { path: "store/count.txt", note: long },
    { path: "count.txt", note: "```mermaid\nflowchart TD\n  A --> B --> C --> D\n```" },
  ]);
  const notice = notices.filter({ hasText: "Weigh the harvest" });
  await notice.waitFor();
  await page.goto(review.items[0].url);
  await page.locator(".note").waitFor();
  execFileSync(rvw, ["open", "--browser"], options);
  const second = await page.context().browser().newPage();
  const launch = readFileSync(join(env.HOME, "launch"), "utf8");
  await second.goto(pathToFileURL(launch).href, { waitUntil: "commit" });
  await second.locator(".launcher .entry").first().waitFor();
  await second.goto(review.items[0].url);
  await second.locator(".note").waitFor();
  const other = submit("Another harvest");
  const about = { hasText: "Blocking review · Another harvest" };
  const told = notices.filter(about);
  await told.waitFor();
  const toldThere = second.locator(".messages > div").filter(about);
  await toldThere.waitFor();
  await changeAndRead(page, { "viewer.open_summary": "first" });
  await page.keyboard.press("Shift+l");
  await page.locator(".entry button").filter({ hasText: "Another harvest" }).first().click();
  await told.waitFor({ state: "detached" });
  await toldThere.waitFor({ state: "detached" });
  // The first time it opens on its summary. A key for the place under that shows it, and
  // marks nothing.
  const summary = page.locator(".summary");
  await summary.getByText("Reads the scale.").waitFor();
  await page.keyboard.press("x");
  await summary.waitFor({ state: "detached" });
  // Without a list it opens at the first change, not at the first file. The review
  // before showed the same file and line, and is gone now.
  await page.locator('.code[aria-label="basket/count.txt"] .row.active').waitFor();
  assert.match(await page.locator(".code .row.active").textContent(), /90.*measured/);
  // It also goes through the changed files, and from change to change.
  const at = (path, line) =>
    page
      .locator(`.code[aria-label="${path}"] .row.active`)
      .filter({ hasText: new RegExp(`${line}$`) })
      .waitFor();
  const asked = [];
  const ask = (r) => r.url().endsWith("/owner/file_tree") && asked.push(r);
  page.on("request", ask);
  for (const [key, path] of [
    ["j", "store"],
    ["k", "basket"],
    ["Alt+ArrowDown", "store"],
    ["Alt+ArrowUp", "basket"],
    ["j", "store"],
  ]) {
    await page.keyboard.press(key);
    await at(`${path}/count.txt`, "measured");
  }
  // The daemon compares the whole tree for each of these. The steps need one.
  page.off("request", ask);
  assert.ok(asked.length <= 2, `${asked.length} requests for the files`);
  // x marks the open file as read, and takes the mark back. The explorer counts such files.
  const counted = (n, tab = page) =>
    tab.locator(".readFiles").getByLabel(`${n} read`, { exact: true }).waitFor();
  const inTree = (path) => page.locator(`.file[data-path="${path}"]`);
  await counted("0 of 3");
  // It goes on to the next one, which a second press at once does not mark.
  const instead = page.locator(".empty").filter({ hasText: "This is a symbolic link" });
  const marks = async (n) => {
    const count = page.locator(".readFiles").getByLabel(`${n} read`, { exact: true });
    for (const end = Date.now() + 5000; !(await count.count()); await frames(page)) {
      assert.ok(Date.now() < end, `${n} are not marked`);
      await page.keyboard.press("x");
    }
  };
  await button("Mark as read and next").waitFor();
  // Nor does a later one while there is nothing to see of it.
  const unseen = Promise.withResolvers();
  await page.route("**/owner/file_rows", async (route) => {
    await unseen.promise;
    await route.continue();
  });
  await page.keyboard.press("x");
  await page.locator(".empty").filter({ hasText: "Opening…" }).waitFor();
  // Its clock is ahead and stands still, so that "at once" is that on a slow machine too.
  await page.evaluate(() => {
    const now = performance.now.bind(performance);
    const later = now() + 10_000;
    performance.now = () => later;
    window.goesOn = () => {
      performance.now = () => now() + 10_000;
    };
  });
  await page.keyboard.press("x");
  unseen.resolve();
  await instead.waitFor();
  await page.keyboard.press("x");
  await page.evaluate(() => window.goesOn());
  await page.unrouteAll({ behavior: "wait" });
  await counted("1 of 3");
  await notices.filter({ hasText: "Marked as read · 1 of 3" }).waitFor();
  // From the last one it goes to those above, and with none left it stays.
  await marks("2 of 3");
  await notices.filter({ hasText: "1 left, from the top" }).waitFor();
  await at("basket/count.txt", "measured");
  await marks("3 of 3");
  await button("Mark as unread").waitFor();
  await at("basket/count.txt", "measured");
  // Taking a mark back stays too.
  await marks("2 of 3");
  await at("basket/count.txt", "measured");
  await page.keyboard.press("k");
  await notices.filter({ hasText: "This is the first changed file" }).waitFor();
  for (const _ of "12") await page.keyboard.press("j");
  await instead.waitFor();
  await page.keyboard.press("x");
  await counted("1 of 3");
  await page.keyboard.press("k");
  await at("store/count.txt", "measured");
  for (const path of ["store", "store/count.txt"])
    await inTree(path).getByLabel("Read", { exact: true }).waitFor();
  await button("Mark as unread").waitFor();
  await page.keyboard.press("x");
  await counted("0 of 3");
  // A step that comes before the explorer tells which file is first starts there too.
  const files = Promise.withResolvers();
  const holdFiles = async (route) => {
    await files.promise;
    await route.continue();
  };
  await second.route("**/owner/file_tree", holdFiles);
  const listing = second.waitForRequest("**/owner/file_tree");
  await second.goto(page.url());
  await listing;
  await second.keyboard.press("j");
  files.resolve();
  await second.locator('.code[aria-label="store/count.txt"] .row.active').waitFor();
  await second.goBack();
  await second.locator('.code[aria-label="basket/count.txt"] .row.active').waitFor();
  await second.unroute("**/owner/file_tree", holdFiles);
  // Another window hears of it, and so does one that opens later.
  await counted("0 of 3", second);
  await page.keyboard.press("x");
  await counted("1 of 3", second);
  await second.reload();
  await counted("1 of 3", second);
  await second.close();
  await page.keyboard.press("k");
  await at("store/count.txt", "measured");
  // Hidden ones leave the tree with their folder, and the steps pass over them.
  await button("Hide read files").click();
  await inTree("store/count.txt").waitFor();
  await page.keyboard.press("k");
  await at("basket/count.txt", "measured");
  await inTree("store").waitFor({ state: "detached" });
  await inTree("count.txt").waitFor();
  await page.keyboard.press("j");
  await page.locator(".empty").filter({ hasText: "This is a symbolic link" }).waitFor();
  await page.keyboard.press("k");
  await at("basket/count.txt", "measured");
  await button("Show read files").click();
  await inTree("store").waitFor();
  await page.keyboard.press("j");
  await at("store/count.txt", "measured");
  // A second key while the code for the first one is not there keeps the focus.
  await page.locator(".code:focus").waitFor();
  const rows = Promise.withResolvers();
  await page.route("**/owner/file_rows", (route) => rows.promise.then(() => route.continue()));
  await page.keyboard.press("z");
  await page.waitForFunction(() => document.activeElement === document.body);
  await page.keyboard.press("z");
  rows.resolve();
  await page.locator(".code:focus").waitFor();
  await page.unrouteAll({ behavior: "wait" });
  // A changed link cannot be shown, and is not passed over without a word.
  await page.keyboard.press("Alt+ArrowDown");
  await instead.waitFor();
  // The start page gives the focus back also to what is said in place of the code.
  await page.keyboard.press("Shift+l");
  await page.locator(".launcher").waitFor();
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => document.activeElement.matches(".empty"));
  // The end says what is left. A held key stays there. The next step goes on, and x is
  // still for the file.
  await page.keyboard.down("j");
  await notices.filter({ hasText: "This is the last changed file · 2 not read" }).waitFor();
  await page.keyboard.down("j");
  await page.keyboard.up("j");
  await frames(page);
  assert.equal(await notices.filter({ hasText: "from the top" }).count(), 0);
  await instead.waitFor();
  await page.keyboard.press("j");
  await at("basket/count.txt", "measured");
  await notices.filter({ hasText: "2 not read, from the top" }).waitFor();
  // A step whose request gets no answer is not the end of all steps. A press after
  // ten seconds asks again.
  await page.keyboard.press("j");
  await at("store/count.txt", "measured");
  const lost = Promise.withResolvers();
  let waits = false;
  await page.route("**/owner/file_tree", (route) => {
    if (waits || !route.request().postDataJSON().changed_only) return route.continue();
    waits = true;
    lost.resolve();
  });
  await page.reload();
  await at("store/count.txt", "measured");
  await lost.promise;
  await page.keyboard.press("k");
  await page.evaluate(() => {
    const now = performance.now.bind(performance);
    performance.now = () => now() + 10_000;
  });
  await page.keyboard.press("k");
  await at("basket/count.txt", "measured");
  await page.unrouteAll({ behavior: "ignoreErrors" });
  const revised = agent("revise", {
    review_id: other.review_id,
    head: "second",
    items: [
      { path: "basket/count.txt" },
      { path: ".cargo/audit.txt", lines: [[60, 71]] },
      { path: ".cargo/audit.txt", lines: [[20, 20]] },
    ],
  });
  await notices.filter({ hasText: "Blocking review · New changes · Another harvest" }).waitFor();
  // The revision before leads to what changed since, and the list marks it. An
  // entry without lines opens at the first change of its file.
  await page.goto(revised.items[0].url);
  await at("basket/count.txt", "measured");
  // The bar wraps before it cuts a short title.
  const title = page.locator(".toolbar h1");
  for (const width of [580, 600, 620, 640, 900, 920, 940, 960]) {
    await page.setViewportSize({ width, height: 720 });
    const cut = await title.evaluate((title) => {
      const text = title.textContent;
      title.textContent = "Check the compact header";
      const cut = title.scrollWidth - title.clientWidth;
      title.textContent = text;
      return cut;
    });
    assert.ok(cut <= 0, `${cut} px of the title are cut at ${width} px`);
  }
  await page.setViewportSize({ width: 1280, height: 720 });
  await since(page, 1);
  await at(".cargo/audit.txt", "fresh 20");
  const marked = page.locator(".item").filter({ hasText: "Changed" });
  await marked.first().waitFor();
  assert.equal(await marked.filter({ hasText: "audit.txt" }).count(), 2);
  assert.equal(await marked.count(), 2);
  // A jump to a new block starts at the lines that it replaced.
  await wholeReview(page).click();
  await page.keyboard.press("k");
  await at("basket/count.txt", "measured");
  await page.keyboard.press("j");
  await at(".cargo/audit.txt", "fresh 60");
  await frames(page);
  const edges = await page.locator(".code").evaluate((el) => {
    const { top, bottom } = el.getBoundingClientRect();
    const rows = [...el.querySelectorAll(".row")];
    const box = (text) =>
      rows.find((row) => row.textContent.endsWith(text)).getBoundingClientRect();
    return [box("line 60").top - top, bottom - box("fresh 71").bottom];
  });
  assert.ok(edges[0] >= -1 && edges[1] >= 0, `${edges} px of room`);
  // Below a long one the new code still has more than half of the pane.
  await page.keyboard.press("j");
  await at(".cargo/audit.txt", "fresh 20");
  await frames(page);
  const share = await page.locator(".code").evaluate((el) => {
    const { top, height } = el.getBoundingClientRect();
    return (el.querySelector(".row.active").getBoundingClientRect().top - top) / height;
  });
  assert.ok(share < 0.5, `the new code starts at ${share} of the pane`);
  // At the end a step says what is left. Checking off goes on to it.
  await page.keyboard.press("j");
  await notices.filter({ hasText: "This is the last entry · 3 not read" }).waitFor();
  await at(".cargo/audit.txt", "fresh 20");
  // That is not expected, so neither the end of a double press nor a held key checks
  // off the entry there. The clock stands still, so only a step ends "at once".
  const checks = [];
  const checked = (r) => r.url().endsWith("/owner/check_item") && checks.push(r);
  page.on("request", checked);
  await page.evaluate(() => {
    window.clock = performance.now.bind(performance);
    const now = performance.now();
    performance.now = () => now;
  });
  await page.keyboard.press("x");
  await notices.filter({ hasText: "2 left, from the top" }).waitFor();
  await at("basket/count.txt", "measured");
  await page.keyboard.press("x");
  await button("Check off and next").click();
  await page.keyboard.press("j");
  await at(".cargo/audit.txt", "fresh 60");
  await page.keyboard.press("k");
  await at("basket/count.txt", "measured");
  await page.keyboard.down("x");
  await at(".cargo/audit.txt", "fresh 60");
  for (let i = 0; i < 3; i++) await page.keyboard.down("x");
  await page.keyboard.up("x");
  await page.keyboard.press("k");
  await at("basket/count.txt", "measured");
  await page.locator(".progress").filter({ hasText: "2/3" }).waitFor();
  // Only the mark from the revision before counts, on a file that did not change since.
  await counted("1 of 4");
  assert.equal(checks.length, 2);
  page.off("request", checked);
  await page.evaluate(() => {
    performance.now = window.clock;
  });
  // A file that is opened by its name is the entry it has on the list, the first
  // one that is not checked off.
  const entry = (n) => page.locator(`.item.current[data-item="${revised.items[n].id}"]`).waitFor();
  await page.locator('.file[data-path=".cargo/audit.txt"]').click();
  await at(".cargo/audit.txt", "fresh 60");
  await entry(1);
  await page.keyboard.press("x");
  await page.locator(".progress").filter({ hasText: "3/3" }).waitFor();
  await page.locator(".item input").nth(2).click();
  await page.locator(".progress").filter({ hasText: "2/3" }).waitFor();
  await page.locator('.file[data-path="basket/count.txt"]').click();
  await entry(0);
  await page.keyboard.press("Control+p");
  await page.getByRole("combobox", { name: "Find a file" }).fill("audit.txt");
  await page.keyboard.press("Enter");
  await at(".cargo/audit.txt", "fresh 20");
  await entry(2);
  await page.goBack();
  await entry(0);
  // The file that is open stays at its entry, also when that is checked off.
  await page.keyboard.press("j");
  await at(".cargo/audit.txt", "fresh 60");
  await page.locator('.file[data-path=".cargo/audit.txt"]').click();
  // A step that the daemon hears of after a show wins over it.
  const heard = (text) =>
    page.waitForResponse((r) => {
      if (!r.url().endsWith("/owner/viewer_state") || !r.ok()) return false;
      return r.request().postDataJSON().context.target?.text === text;
    });
  let step = heard("measured");
  await page.keyboard.press("k");
  await entry(0);
  await step;
  // The lines of an entry are those of the review. With another commit on screen the
  // name opens only the file, and a click on the entry brings the review's own.
  const another = async () => {
    agent("show", { review_id: other.review_id, at: "main" });
    await page.locator('.selector[aria-label="At"]').filter({ hasText: "main" }).waitFor();
  };
  const byName = async (name) => {
    await page.keyboard.press("Control+p");
    await page.getByRole("combobox", { name: "Find a file" }).fill(name);
    await page.keyboard.press("Enter");
  };
  await another();
  await byName("audit.txt");
  await page.locator('.code[aria-label=".cargo/audit.txt"]').waitFor();
  assert.ok(await button("Check off and next").isDisabled());
  step = heard("fresh 20");
  await page.locator(".itemLink").nth(2).click();
  await at(".cargo/audit.txt", "fresh 20");
  await step;
  // Nor does a check record an entry that is open with other lines.
  await another();
  await at(".cargo/audit.txt", "line 20");
  // More presses and clicks while its lines are on the way do not load them again.
  const loads = [];
  const own = Promise.withResolvers();
  const first = Promise.withResolvers();
  await page.route("**/owner/get_review", async (route) => {
    loads.push(route.request().postDataJSON());
    first.resolve();
    await own.promise;
    await route.continue();
  });
  for (let i = 0; i < 2; i++) await page.keyboard.press("x");
  for (let i = 0; i < 2; i++) await page.locator(".itemLink").nth(2).click();
  await first.promise;
  await frames(page);
  assert.equal(loads.length, 1, JSON.stringify(loads));
  step = heard("fresh 20");
  own.resolve();
  await notices.filter({ hasText: "Showing the lines of this entry" }).waitFor();
  await at(".cargo/audit.txt", "fresh 20");
  await step;
  await page.locator(".progress").filter({ hasText: "2/3" }).waitFor();
  await page.unroute("**/owner/get_review");
  // One without lines opens at the first change, also with another commit on screen.
  await another();
  await page.locator(".itemLink").first().click();
  await entry(0);
  await at("basket/count.txt", "measured");
  // One that is on no list leaves the place there.
  await byName("weigh");
  await page.locator('.code[aria-label="attic/weigh.txt"]').waitFor();
  await entry(0);
  assert.ok(await button("Check off and next").isDisabled());
  await page.keyboard.press("x");
  await notices.filter({ hasText: "This is not the marked entry" }).waitFor();
  // Checking off all entries of a file does not mark it, because they can leave out
  // lines of its change. A step still stops there, and passes over the marked one.
  await page.locator(".item input").nth(2).click();
  await page.locator(".progress").filter({ hasText: "3/3" }).waitFor();
  await inTree(".cargo/audit.txt").waitFor();
  assert.equal(await inTree(".cargo/audit.txt").getByLabel("Read", { exact: true }).count(), 0);
  await counted("1 of 4");
  const exploration = await page.evaluate(async (repo) => {
    const { owner } = await import("/session.js");
    const reply = await owner("explore", { repo, at: "second", compare: "main" });
    return (await reply.json()).exploration_id;
  }, repo);
  await page.goto(new URL(`/#explore=${exploration}`, page.url()).href);
  await page.reload();
  await at(".cargo/audit.txt", "fresh 20");
  await counted("1 of 4");
  await button("Hide read files").click();
  await page.keyboard.press("j");
  await at("basket/count.txt", "measured");
  await page.keyboard.press("k");
  await at(".cargo/audit.txt", "fresh 20");
  await page.keyboard.press("j");
  await at("basket/count.txt", "measured");
  await page.keyboard.press("j");
  await instead.waitFor();
  await button("Show read files").click();
  await stepsOverRemoved(page, { git, commit, repo });
  agent("withdraw", { review_id: other.review_id });
  // A link to a place shows that, and so does an agent. A new revision has its summary.
  const linked = submit("Linked harvest", [{ path: "basket/count.txt" }]);
  // Nor has the review by itself one, once it was opened.
  for (const { url } of [linked.items[0], linked]) {
    await page.goto("about:blank");
    await page.goto(url);
    await at("basket/count.txt", "measured");
    assert.equal(await summary.count(), 0);
  }
  // With a list, a file that is not on it is only marked. This one has its mark from before.
  await byName("store/count.txt");
  const apart = page.locator('.code[aria-label="store/count.txt"] .row.active');
  await apart.waitFor();
  await page.keyboard.press("x");
  await button("Mark as read").waitFor();
  await page.keyboard.press("x");
  await button("Mark as unread").waitFor();
  await apart.waitFor();
  agent("revise", { review_id: linked.review_id, head: "change", notes: "Weighed again." });
  // The daemon refuses a show while the window tells it of another revision.
  const reported = page.waitForResponse((r) => {
    if (!r.url().endsWith("/owner/viewer_state") || !r.ok()) return false;
    return r.request().postDataJSON().context.snapshot.revision === 2;
  });
  await news(page).waitFor();
  await fillsBar(page);
  await news(page).click();
  await summary.getByText("Weighed again.").waitFor();
  await reported;
  const scale = [{ path: "basket/count.txt", lines: [90, 90], quote: "measured" }];
  agent("show", { review_id: linked.review_id, locations: scale });
  await summary.waitFor({ state: "detached" });
  await at("basket/count.txt", "measured");
  agent("withdraw", { review_id: linked.review_id });
  await changeAndRead(page, { "viewer.open_summary": "never" });
  // A step from a file under its old name goes on from the new one, also when the
  // part of the list that is there has neither.
  // Its lines are not counted, and the summary says only how many files there are.
  execFileSync(rvw, ["config", "set", "git.stats_files=1"], options);
  const moved = agent("submit", { repo, base: "main", head: "moved", title: "Moved" });
  execFileSync(rvw, ["config", "unset", "git.stats_files"], options);
  await page.route("**/owner/file_tree", (route) => {
    const input = route.request().postDataJSON();
    const postData = input.changed_only ? { ...input, limit: 3 } : input;
    return route.continue({ postData });
  });
  const near = page.waitForResponse(
    (r) => r.url().endsWith("/owner/file_tree") && r.request().postDataJSON().changed_only,
  );
  await page.goto(moved.url);
  await at("basket/count.txt", "measured");
  await (await near).finished();
  await button("Summary").click();
  await page
    .locator(".summary small")
    .filter({ hasText: /^4 files · Revision 1$/ })
    .waitFor();
  await page.keyboard.press("Escape");
  agent("show", {
    review_id: moved.review_id,
    locations: [{ path: "attic/weigh.txt", side: "base", lines: [1, 1] }],
  });
  await page.locator(".code .row.active").filter({ hasText: "Weigh each basket" }).waitFor();
  await page.locator(".code").focus();
  await page.keyboard.press("k");
  await at("store/count.txt", "measured");
  await page.unrouteAll({ behavior: "wait" });
  agent("withdraw", { review_id: moved.review_id });

  // The lines of an entry are at one height, whatever the length of its note, and
  // below the card, also at the right in Split.
  const points = "- A point of the note.\n".repeat(40);
  const placed = submit("Where the lines are", [
    { path: "store/count.txt", lines: [[60, 62]], note: "Short." },
    { path: "basket/count.txt", lines: [[60, 62]], note: points },
  ]);
  await page.goto(placed.items[0].url);
  await at("store/count.txt", "line 60");
  await setLayout(page, "Split");
  await page.locator(".code.split .row.active").waitFor();
  const stands = () =>
    page.evaluate(() => [
      document.querySelector(".code .row.active").getBoundingClientRect().top,
      document.querySelector(".note").getBoundingClientRect().bottom,
    ]);
  await page.keyboard.press("j");
  await at("basket/count.txt", "line 60");
  await button("Collapse").waitFor();
  const [stood, card] = await stands();
  assert.ok(stood >= card, `the line at ${stood} px, and the card down to ${card} px`);
  // A step to a line that is behind the card brings it out.
  await page.locator(".code").evaluate((el) => {
    el.scrollTop = 88 * el.querySelector(".row").offsetHeight;
  });
  await page.keyboard.press("Alt+ArrowDown");
  await at("basket/count.txt", "measured");
  const [change] = await stands();
  assert.ok(change >= card, `the change at ${change} px, and the card down to ${card} px`);
  await page.keyboard.press("k");
  await at("store/count.txt", "line 60");
  assert.equal((await stands())[0], stood);
  await setLayout(page, "Unified");
  agent("withdraw", { review_id: placed.review_id });

  // Code cannot go down to below a card near the start of a file. There the note opens
  // by itself only beside the lines, and never opens to close again.
  const early = submit("The first lines", [
    { path: "store/count.txt", lines: [[60, 62]], note: points },
    { path: "basket/count.txt", lines: [[3, 6]], note: points },
  ]);
  const usual = page.viewportSize();
  await page.goto(early.items[0].url);
  await at("store/count.txt", "line 60");
  await page.evaluate(() => {
    const step = () => {
      const card = document.querySelector(".note.expanded")?.getBoundingClientRect();
      const row = document.querySelector('.code[aria-label="basket/count.txt"] .row.active');
      const text = row?.querySelector(".cell:last-child .source").firstChild;
      if (card && text) {
        const ink = document.createRange();
        ink.selectNodeContents(text);
        const { left, right, top } = ink.getBoundingClientRect();
        if (right > card.left && left < card.right && top < card.bottom) window.covered = true;
      }
      requestAnimationFrame(step);
    };
    step();
  });
  const noteButton = (name) =>
    page.locator(".noteFrame").getByRole("button", { name, exact: true });
  for (const [width, height, layout, opens] of [
    [700, 800, "Unified", false],
    [1000, 700, "Split", false],
    [1280, 720, "Unified", true],
  ]) {
    await page.setViewportSize({ width, height });
    await setLayout(page, layout);
    await page.locator(".code").focus();
    await page.keyboard.press("j");
    await at("basket/count.txt", "line 3");
    await noteButton(opens ? "Collapse" : "Expand").waitFor();
    await frames(page);
    assert.equal(
      await page.locator(".note.expanded").count(),
      opens ? 1 : 0,
      `${layout}, ${width}`,
    );
    await page.keyboard.press("k");
    await at("store/count.txt", "line 60");
    await noteButton("Collapse").waitFor();
  }
  assert.equal(await page.evaluate(() => window.covered), undefined);
  // A card that opened by itself leaves the page keys to the code. The pointer is on
  // neither of them, and moved before the card came.
  await page.mouse.move(8, 8);
  await page.keyboard.press("j");
  await at("basket/count.txt", "line 3");
  await page.keyboard.press("k");
  await at("store/count.txt", "line 60");
  await noteButton("Collapse").waitFor();
  await page.keyboard.press("PageDown");
  await page.waitForFunction(
    () => !/line 60$/.test(document.querySelector(".code .row.active").textContent),
  );
  assert.equal(await page.locator(".note.expanded").evaluate((el) => el.scrollTop), 0);
  // What was open before it closes first, and nothing of the card shows under Summary.
  const over = page.getByRole("region", { name: "Review summary" });
  for (const first of ["newest", "pointed"]) {
    await changeAndRead(page, { "viewer.close_first": first });
    await page.keyboard.press("i");
    await over.hover();
    await page.keyboard.press("j");
    await at("basket/count.txt", "line 3");
    await page.keyboard.press("k");
    await at("store/count.txt", "line 60");
    await noteButton("Expand").waitFor();
    await page.keyboard.press("q");
    await over.waitFor({ state: "hidden" });
    await noteButton("Collapse").waitFor();
    await page.keyboard.press("q");
    await noteButton("Expand").waitFor();
  }
  await page.mouse.move(8, 8);
  // It gives way when the window leaves no room beside the lines, and comes back with it.
  await page.keyboard.press("j");
  await noteButton("Collapse").waitFor();
  await setLayout(page, "Split");
  await page.setViewportSize({ width: 1000, height: 700 });
  await noteButton("Expand").waitFor();
  await page.setViewportSize({ width: 1280, height: 720 });
  await setLayout(page, "Unified");
  await noteButton("Collapse").waitFor();
  await page.setViewportSize({ width: 700, height: 800 });
  await noteButton("Expand").waitFor();
  // What a person opens stays open.
  await page.keyboard.press("Shift+n");
  await noteButton("Collapse").waitFor();
  // So does what they resize, although it opened by itself.
  await page.keyboard.press("Shift+n");
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.keyboard.press("k");
  await at("store/count.txt", "line 60");
  await page.keyboard.press("j");
  await at("basket/count.txt", "line 3");
  const lower = page.getByRole("separator", { name: "Resize the note height" });
  await lower.press("ArrowUp");
  await page.setViewportSize({ width: 700, height: 800 });
  await frames(page);
  await frames(page);
  await noteButton("Collapse").waitFor();
  await lower.dblclick();
  await page.setViewportSize(usual);
  await frames(page);
  assert.equal(await page.locator(".note.expanded").count(), 1);
  agent("withdraw", { review_id: early.review_id });

  // A diagram that is drawn after the code is shown does not move it.
  const drawn = Promise.withResolvers();
  const later = (route) => drawn.promise.then(() => route.continue());
  await page.route("**/diagram.html", later);
  await page.goto(review.items[2].url);
  const code = page.locator('.code[aria-label="count.txt"]');
  await code.locator(".source").first().waitFor();
  await page.locator(".note.expanded pre").waitFor();
  const before = await code.boundingBox();
  drawn.resolve();
  await page.locator(".note canvas").waitFor();
  await frames(page);
  assert.deepEqual(await code.boundingBox(), before);
  await page.unroute("**/diagram.html", later);

  // Files of one name show their folders, and one without a folder shows none.
  await page.goto(review.items[0].url);
  await page.locator(".note").waitFor();
  assert.deepEqual(await page.locator(".itemLink .folder").allTextContents(), ["basket", "store"]);
  // A long folder gives way, and not the marks after it.
  const cut = await page.locator(".items").evaluate((list) => {
    const folder = list.querySelector(".folder");
    const name = folder.textContent;
    folder.textContent = "a-long-folder-name/".repeat(5);
    const fits = list.scrollWidth <= list.clientWidth;
    folder.textContent = name;
    return !fits;
  });
  assert.ok(!cut, "a long folder makes the reading list wider than its panel");
  // The bar over the code stays as it is for a file with a longer name, up to one
  // that has to be cut.
  for (const width of [500, 620, 1024, 1280, 1366, 1920]) {
    await page.setViewportSize({ width, height: 720 });
    const rows = await page.locator(".toolbar").evaluate((bar) => {
      const [title, name] = ["h1", ".path .name"].map((part) => bar.querySelector(part));
      const texts = [title.textContent, name.textContent];
      title.textContent = "Weigh the harvest of each basket again";
      const heights = ["main.ts", "server-action-reducer.ts", "a_long_name_".repeat(20)].map(
        (text) => {
          name.textContent = text;
          const { x, y } = bar.querySelector(".tools").getBoundingClientRect();
          return [bar.offsetHeight, x, y, name.clientWidth / name.scrollWidth];
        },
      );
      // The room that is kept for a longer name takes no row from a short one.
      name.textContent = "main.ts";
      const folders = bar.querySelector(".folders");
      const slot = bar.querySelector(".pathSlot");
      folders.remove();
      const height = bar.offsetHeight;
      slot.style.minWidth = "min-content";
      heights.push([height, bar.offsetHeight]);
      slot.style.minWidth = "";
      name.before(folders);
      [title.textContent, name.textContent] = texts;
      return heights;
    });
    const [short, ordinary, long, [height, least]] = rows;
    assert.deepEqual(ordinary.slice(0, 3), short.slice(0, 3), `at ${width} px`);
    assert.deepEqual(long.slice(0, 3), short.slice(0, 3), `a long name at ${width} px`);
    assert.ok(short[3] === 1 && long[3] < 1, `what is cut at ${width} px`);
    // The note gives way to an ordinary name.
    if (width >= 1280) assert.ok(ordinary[3] > 0.7, `${ordinary[3]} of a name at ${width} px`);
    assert.equal(height, least, `a short name costs a row at ${width} px`);
    // An entry without a note leaves the pickers, the path and the buttons in place.
    const places = await page.locator(".readerHead").evaluate((head) => {
      const parts = () =>
        [".against", ".path", ".tools"].map((part) => {
          const { x, y } = head.querySelector(part).getBoundingClientRect();
          return [x, y];
        });
      const note = head.querySelector(".note");
      const slot = note.parentElement;
      const before = parts();
      note.remove();
      const after = parts();
      slot.append(note);
      return [before, after];
    });
    assert.deepEqual(places[0], places[1], `at ${width} px`);
  }
  await page.setViewportSize({ width: 1280, height: 720 });
  // A long note is a pane over the code, which stays where it was for a short one.
  const heights = () =>
    page.evaluate(() => [
      document.querySelector(".noteFrame").offsetHeight,
      document.querySelector(".code").getBoundingClientRect().top,
    ]);
  const [closed, top] = await heights();
  await page.keyboard.press("j");
  await button("Collapse").waitFor();
  const [open, same] = await heights();
  assert.ok(open > 0.35 * 720 && open > closed, `${open} px of note`);
  assert.equal(same, top);
  const lengths = submit("A long and a short note", [
    { path: "store/count.txt", note: long },
    { path: "basket/count.txt", note: "Some words of a note. ".repeat(13) },
  ]);
  await resizesNote(page, lengths.items[0].url);
  await movesNote(page, review.items);
  agent("withdraw", { review_id: lengths.review_id });
  await page.goto(review.items[1].url);
  await page.locator(".note.expanded").waitFor();
  // Hidden until the file is there.
  await page.locator(".code .source").first().waitFor();
  // The button and the key do the same. The keys scroll what is open, and Escape closes it.
  const full = page.locator(".note.expanded");
  const focused = (selector) =>
    page.waitForFunction((s) => document.activeElement.matches(s), selector);
  await page.keyboard.press("Escape");
  await button("Expand").waitFor();
  assert.deepEqual(await heights(), [closed, top]);
  await focused(".code");
  for (const shown of [1, 0]) {
    await page.keyboard.press("Shift+n");
    await button(shown ? "Collapse" : "Expand").waitFor();
    await focused(shown ? ".note" : ".code");
  }
  // All of the closed bar opens it. Collapse fills the corner of the pane, over its edges,
  // also while the note is scrolled, and the text has the full width below it.
  const place = await page.locator(".noteSlot").boundingBox();
  await page.mouse.click(place.x + place.width - 1, place.y + place.height - 2);
  await full.waitFor();
  const bar = await page.locator(".noteTitle").boundingBox();
  const right = bar.x + bar.width - 4;
  const [above, below] = [bar.y + 3, bar.y + bar.height - 2];
  await full.evaluate((el) => el.scrollTo(0, 90));
  const corner = await page.evaluate(
    (points) =>
      points.map(([x, y]) => document.elementFromPoint(x, y).closest("button")?.ariaExpanded),
    [
      [right, above],
      [right, below],
      [right - 70, above],
      [right - 70, below],
    ],
  );
  assert.deepEqual(corner, Array(4).fill("true"));
  const free = await page.evaluate(() => {
    const { left } = document.querySelector(".noteFrame > button").getBoundingClientRect();
    const text = document.createRange();
    text.selectNodeContents(document.querySelector(".note > div"));
    return [...text.getClientRects()].some((ink) => ink.right > left + 20);
  });
  assert.ok(free, "the text leaves a strip under the button empty");
  // A click on the text at the top is for the text.
  await page.mouse.click(place.x + 40, below + 14);
  await button("Collapse").waitFor();
  await page.mouse.click(right, above);
  await button("Expand").waitFor();
  // Closing the start page leaves the focus where it was too.
  await page.keyboard.press("Shift+l");
  await focused(".launcher input");
  await page.keyboard.press("Escape");
  await focused(".code");
  await page.keyboard.press("Shift+n");
  await focused(".note");
  await page.setViewportSize({ width: 1280, height: 420 });
  // Its diagram is drawn once it is in view, in another height than its text. A key that
  // jumps, as without smooth scrolling, would pass it by.
  await full
    .locator(".md-diagram, [data-diagram]")
    .first()
    .evaluate((diagram) => diagram.scrollIntoView());
  await full.locator("canvas").waitFor();
  await page.keyboard.press("End");
  await page.waitForFunction(() => {
    const { scrollTop, scrollHeight, clientHeight } = document.querySelector(".note");
    return scrollTop > 0 && scrollTop + clientHeight >= scrollHeight - 1;
  });
  await page.keyboard.press("k");
  await full.waitFor({ state: "detached" });
  await page.setViewportSize({ width: 1280, height: 720 });

  // No answer is chosen as the window opens, and the focus is on none. A button's
  // name does not hold its key.
  const dialog = page.getByRole("dialog");
  const comment = dialog.getByLabel("Comment (optional)");
  const chosen = dialog.locator(".option[aria-pressed=true]");
  const respond = page.locator(".top").getByRole("button", { name: "Respond", exact: true });
  assert.match(await respond.getAttribute("title"), /^Respond \(r\)$/);
  await respond.click();
  await focused("dialog .choosing");
  assert.equal(await chosen.count(), 0);
  const approve = dialog.getByRole("button", { name: "Approve", exact: true });
  assert.equal(await approve.getAttribute("aria-keyshortcuts"), "1");
  // An answer can be cleared again with its number, after something else, and with a click.
  const state = async (label, text) => {
    await dialog.getByText(label ? `The agent gets “${label}”` : "This approves nothing").waitFor();
    assert.deepEqual(await chosen.locator("bdi").allTextContents(), label ? [label] : []);
    assert.equal(await comment.inputValue(), text);
  };
  await state(undefined, "");
  await page.keyboard.press("1");
  await state("Approve", "");
  await page.keyboard.press("Home");
  await page.keyboard.press("1");
  await state(undefined, "");
  await page.keyboard.press("Home");
  await approve.click();
  await state("Approve", "");
  await approve.click();
  await state(undefined, "");
  // A double click chooses, and Enter goes on.
  await approve.dblclick();
  await state("Approve", "");
  await page.keyboard.press("Enter");
  await focused("dialog textarea");
  await page.keyboard.press("1");
  await state("Approve", "1");
  const again = async () => {
    await comment.fill("");
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "detached" });
    await page.keyboard.press("r");
    await focused("dialog .choosing");
  };
  // A number that text follows at once was the start of it, and a letter goes on
  // from the answer. In the comment every key is text.
  for (const [typed, label, text] of [
    ["1looks good", "Approve", "looks good"],
    ["1looks good 1", "Approve", "looks good 1"],
    ["1. rename this", undefined, "1. rename this"],
    ["1 nit left", undefined, "1 nit left"],
    ["11 files wrong", undefined, "11 files wrong"],
    ["12 files wrong", undefined, "12 files wrong"],
    ["17 files wrong", undefined, "17 files wrong"],
    ["really good", undefined, "really good"],
    ["r1. rename this", undefined, "r1. rename this"],
  ]) {
    await again();
    await page.keyboard.type(typed);
    await state(label, text);
  }
  // The answer is then as it was before the number.
  await again();
  await page.keyboard.press("2");
  await page.keyboard.press("Home");
  await page.keyboard.type("1 nit");
  await state("Request changes", "1 nit");
  // After a while the number is about the answers again.
  await again();
  await page.evaluate(() => {
    const now = performance.now.bind(performance);
    let later = 0;
    window.wait = () => {
      later += 5000;
    };
    performance.now = () => now() + later;
  });
  for (const label of ["Approve", undefined, "Approve"]) {
    await page.keyboard.press("1");
    await page.evaluate(() => window.wait());
    await state(label, "");
  }
  // The answer stays then, whatever the comment begins with.
  for (const text of ["- rename this", "`total` is wrong", " (see below)", "7 are wrong"]) {
    await again();
    await page.keyboard.press("2");
    await page.evaluate(() => window.wait());
    await page.keyboard.type(text);
    await state("Request changes", text);
  }
  // A click on an answer is no part of a text either.
  await again();
  await page.keyboard.press("1");
  await dialog.locator(".option").nth(1).click();
  await page.keyboard.type("- rename this");
  await state("Request changes", "- rename this");
  // Nor is a click on the flag. Space is for the flag then.
  await again();
  const flag = dialog.getByRole("button", { name: "Flag this review" });
  await page.keyboard.press("1");
  await flag.click();
  await flag.and(page.locator('[aria-pressed="true"]')).waitFor();
  await page.keyboard.press("Space");
  await flag.and(page.locator('[aria-pressed="false"]')).waitFor();
  await state("Approve", "");
  await page.keyboard.type("- rename this");
  // What is pasted after a number goes into the comment.
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("ControlOrMeta+x");
  await again();
  await page.keyboard.press("1");
  await page.keyboard.press("ControlOrMeta+v");
  await state("Approve", "- rename this");
  await page.keyboard.type("!");
  await state("Approve", "- rename this!");
  await again();
  await page.keyboard.press("ControlOrMeta+v");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  await page.keyboard.press("r");
  await state(undefined, "- rename this");
  // One that was cleared under the pointer does not look like a chosen one.
  await again();
  const looks = (name) =>
    dialog.getByRole("button", { name }).evaluate((el) => {
      const { backgroundColor, boxShadow } = getComputedStyle(el);
      return [backgroundColor, boxShadow];
    });
  await approve.click();
  await approve.click();
  await state(undefined, "");
  const cleared = await looks("Approve");
  await page.keyboard.press("2");
  const taken = await looks("Request changes");
  assert.ok(
    cleared.every((value, i) => value !== taken[i]),
    `${cleared} and ${taken}`,
  );
  // On the answers Enter chooses and goes on, also where it is the key that sends.
  execFileSync(rvw, ["config", "set", 'shortcuts.post=["Enter"]'], options);
  await again();
  const sends = dialog.getByRole("button", { name: "Record response" });
  await sends.locator("kbd").getByText("Enter", { exact: true }).waitFor();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await state("Request changes", "");
  await page.keyboard.press("Enter");
  await focused("dialog textarea");
  await state("Request changes", "");
  execFileSync(rvw, ["config", "unset", "shortcuts.post"], options);
  await sends
    .locator("kbd")
    .getByText(/^(Ctrl|⌘)-Enter$/)
    .waitFor();
  // The key that opens the window writes nothing when it is pressed twice,
  // and a held key chooses or goes on once.
  await again();
  await page.keyboard.press("r");
  await page.keyboard.press("1");
  await page.keyboard.press("Enter");
  await state("Approve", "");
  await comment.fill("");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  await page.keyboard.press("r");
  await focused("dialog .choosing");
  for (const key of ["1", "Enter"]) {
    for (let i = 0; i < 3; i++) await page.keyboard.down(key);
    await page.keyboard.up(key);
    await state("Approve", "");
  }
  await focused("dialog textarea");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  // Text goes to the comment from the first letter, also one that closes a window
  // elsewhere, and the review is done without an answer.
  await page.keyboard.press("r");
  await page.keyboard.type("quite good, 2 totals");
  assert.equal(await comment.inputValue(), "quite good, 2 totals");
  assert.equal(await chosen.count(), 0);
  await page.keyboard.press("Control+Enter");
  const held = page.locator(".top .heldLabel");
  await held.waitFor();
  assert.equal(await held.textContent(), "Responded");
  // It is a command too, because the button goes after some seconds.
  const undo = async () => {
    await page.keyboard.press("?");
    await page.keyboard.type("undo answer");
    await page.keyboard.press("Enter");
    await respond.waitFor();
    await page.keyboard.press("r");
    await focused("dialog .choosing");
  };
  await undo();
  assert.equal(await comment.inputValue(), "quite good, 2 totals");
  assert.equal(await chosen.count(), 0);
  // After Undo the answer is chosen again, and Enter leaves that so.
  await page.keyboard.press("2");
  await comment.fill("Keep the old total.");
  await page.keyboard.press("Control+Enter");
  await held.filter({ hasText: "Request changes" }).waitFor();
  await undo();
  assert.equal(await comment.inputValue(), "Keep the old total.");
  assert.match(await chosen.textContent(), /Request changes/);
  // Cleared, it stays so when the window is opened again.
  await page.keyboard.press("2");
  await state(undefined, "Keep the old total.");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  await page.keyboard.press("r");
  await focused("dialog .choosing");
  await state(undefined, "Keep the old total.");
  await page.keyboard.press("2");
  await page.keyboard.press("Enter");
  assert.match(await chosen.textContent(), /Request changes/);
  assert.equal(await dialog.count(), 1);
  assert.equal(agent("status", { review_id: review.review_id }).review.status, "pending");
  execFileSync(rvw, ["config", "set", "review.undo_ms=500"], options);
  const answered = page.waitForResponse((r) => r.url().endsWith("/owner/respond") && r.ok());
  await page.keyboard.press("Control+Enter");
  await answered;
  await dialog.waitFor({ state: "detached" });
  while (agent("status", { review_id: review.review_id }).review.status !== "responded")
    await page.waitForTimeout(50);

  // Summary of a later revision starts with the answer and what came since, also
  // when the agent wrote nothing for the newest one.
  agent("revise", { review_id: review.review_id, head: "change", notes: "Both totals show." });
  agent("revise", { review_id: review.review_id, head: "change" });
  // Its text is there at once, before anything has formatted it.
  const formatted = Promise.withResolvers();
  const hold = (route) => formatted.promise.then(() => route.continue());
  await page.route("**/owner/markdown", hold);
  await page.goto(new URL(`/r/${review.review_id}`, page.url()).href);
  await page.locator(".note").waitFor();
  await button("Summary").click();
  const plain = (text) => text.replace(/\s/g, "");
  const whole = page.locator(".summary .contents");
  const text = plain(await whole.textContent());
  const parts = [
    "Your answer to revision 1 · Request changes Keep the old total.",
    "New in revision 3 The agent did not say what changed.",
    "New in revision 2 Both totals show.",
    "The whole review Reads the scale.",
  ];
  const found = parts.map((part) => text.indexOf(plain(part)));
  assert.ok(found[0] >= 0 && found.every((n, i) => !i || n > found[i - 1]), text);
  const breaks = (el) => getComputedStyle(el).whiteSpaceCollapse;
  assert.equal(await whole.locator(".md-source").first().evaluate(breaks), "preserve");
  formatted.resolve();
  await whole.locator(".md-source").first().waitFor({ state: "detached" });
  await page.unroute("**/owner/markdown", hold);
  // What is being read stays there when something else about the review changes.
  const said = whole.locator(".markdown").filter({ hasText: "Both totals show." });
  const mine = await said.elementHandle();
  agent("amend", { review_id: review.review_id, revision: 3, mode: "non_blocking" });
  await whole.getByText("The agent can continue without an answer.").waitFor();
  assert.ok(await mine.evaluate((el) => el.isConnected));
  await page.keyboard.press("Escape");
  // The base keeps the name it had in the first revision.
  const base = page.locator('.selector[aria-label="Compare with"]');
  assert.equal((await base.textContent()).trim(), "main");
  await olderRevisions(page, agent, review.review_id, submit("Unanswered harvest").review_id);

  // A changed setting is named as in Settings. Its notice goes by itself, but not
  // from under the pointer.
  await changeAndRead(page, { "notify.setting_ms": 500 });
  execFileSync(rvw, ["config", "set", "viewer.usage_rows=5"], options);
  const changed = notices.filter({ hasText: "Agent harvest changed Usage rows → 5" });
  await changed.hover();
  await page.waitForTimeout(700);
  assert.equal(await changed.count(), 1);
  await page.mouse.move(5, 300);
  await changed.waitFor({ state: "detached" });
  for (const key of ["review.undo_ms", "viewer.usage_rows", "notify.setting_ms"])
    execFileSync(rvw, ["config", "unset", key], options);
  // On the start page a review without a list has no count of what was read, and Enter
  // opens a folder that was typed, not a review of it.
  const bare = submit("Harvest without a list");
  await page.goto(`${new URL(page.url()).origin}/`);
  const row = page.locator(".entry").filter({ hasText: "Harvest without a list" });
  assert.doesNotMatch(await row.textContent(), /read/);
  await page.locator(".launcher input").fill(repo);
  await page.locator(".launcher .repository.chosen").waitFor();
  assert.equal(await row.count(), 1);
  agent("withdraw", { review_id: bare.review_id });
  agent("withdraw", { review_id: review.review_id });
  await page.setViewportSize(size);
}

// The edges of an open note follow the pointer, over code that stays where it is.
async function resizesNote(page, lengths) {
  const note = page.locator(".noteFrame:has(> .expanded)");
  const edge = (label) => page.getByRole("separator", { name: label, exact: true });
  const [lower, left] = [edge("Resize the note height"), edge("Resize the note width")];
  const code = () =>
    page.evaluate(() => {
      const code = document.querySelector(".code");
      const { x, y, width, height } = code.getBoundingClientRect();
      return [x, y, width, height, code.scrollTop, code.querySelector(".row").offsetTop];
    });
  const size = async () => {
    await frames(page);
    const { x, y, width, height } = await note.boundingBox();
    return { left: x, right: x + width, bottom: y + height, height };
  };
  const near = (a, b, what) => assert.ok(Math.abs(a - b) <= 1, `${what}: ${a} px, not ${b}`);
  const [still, start] = [await code(), await size()];
  // At the corner both follow, also in the middle of a drag, and Escape takes them back.
  const by = async (x, y, dx, dy) => {
    await page.mouse.move(x, y);
    await page.mouse.down();
    for (const part of [0.5, 1]) {
      await page.mouse.move(x + dx * part, y + dy * part);
      const now = await size();
      near(now.left, start.left + dx * part, "the left edge");
      near(now.bottom, start.bottom + dy * part, "the lower edge");
      near(now.right, start.right, "the right edge");
      assert.deepEqual(await code(), still);
    }
  };
  await by(start.left + 3, start.bottom - 3, -90, -60);
  await page.keyboard.press("Escape");
  await page.mouse.up();
  assert.deepEqual(await size(), start);
  await by(start.left + 3, start.bottom - 3, -90, -60);
  await page.mouse.up();
  // The keys move an edge, and the size is there again in another window.
  await left.press("ArrowLeft");
  await lower.press("ArrowUp");
  const kept = await size();
  near(kept.left, start.left - 100, "the left edge after a key");
  assert.ok(kept.height < start.height - 60);
  await page.reload();
  // The sizes of the edges are read after the page.
  await page.waitForFunction(
    (left) =>
      document.querySelector(".noteFrame:has(> .expanded)")?.getBoundingClientRect().left === left,
    kept.left,
  );
  assert.deepEqual(await size(), kept);
  // A small window keeps some code below it, and the button.
  await lower.press("ArrowDown");
  await page.mouse.move(kept.left + 200, kept.bottom + 7);
  const usual = page.viewportSize();
  await page.setViewportSize({ width: 500, height: 360 });
  const small = await size();
  const [, y, , height] = await code();
  assert.ok(small.left >= 0 && small.bottom + 40 <= y + height, JSON.stringify(small));
  const { x, width } = await page.getByRole("button", { name: "Collapse" }).boundingBox();
  assert.ok(x >= 0 && x + width <= 500, `the button at ${x} px`);
  // Its edge is at that of the window there, and follows from the first pixels on.
  await left.dblclick();
  await page.mouse.move(3, small.bottom - 60);
  await page.mouse.down();
  await page.mouse.move(8, small.bottom - 60);
  near((await size()).left, 5, "the left edge in a narrow window");
  await page.keyboard.press("Escape");
  await page.mouse.up();
  await page.setViewportSize(usual);
  // The widest note leaves its edge beside that of the side panel.
  await page.mouse.move(start.left, kept.bottom - 60);
  await page.mouse.down();
  await page.mouse.move(0, kept.bottom - 60);
  await page.mouse.up();
  assert.ok((await size()).left < 330);
  // A double click goes back to the size of the start.
  await lower.dblclick();
  await left.dblclick();
  assert.deepEqual(await size(), start);
  await keepsNoteHeight(page, lengths);
}

// A short note ends with its text. A pull beyond that leaves the height for the others.
async function keepsNoteHeight(page, url) {
  const note = page.locator(".noteFrame:has(> .expanded)");
  const size = async () => {
    await frames(page);
    const { x, y, width, height } = await note.boundingBox();
    return { x, y, width, height };
  };
  const go = async (key, name) => {
    await page.keyboard.press(key);
    await page.locator(`.code[aria-label="${name}/count.txt"] .source`).first().waitFor();
    if (!(await note.count())) await page.keyboard.press("Shift+n");
    return size();
  };
  // From the corner, or from the lower edge.
  const pull = async ({ x, y, width, height }, dx, dy) => {
    const from = [dx ? x + 3 : x + width / 2, y + height - (dx ? 3 : 1)];
    await page.mouse.move(...from);
    await page.mouse.down();
    await page.mouse.move(from[0] + dx, from[1] + dy, { steps: 3 });
    await page.mouse.up();
  };
  const near = (a, b, what) => assert.ok(Math.abs(a - b) <= 1, `${what}: ${a} px, not ${b}`);
  await page.goto(url);
  await note.waitFor();
  for (const kept of [undefined, 60]) {
    await change(page, "viewer.note_card_height", kept);
    if (kept)
      await page.waitForFunction(() => document.querySelector(".noteFrame").offsetHeight > 400);
    for (const [dx, dy] of [
      [-60, 3],
      [-60, -3],
      [0, 40],
      [0, 200],
    ]) {
      const what = `${kept} % after ${dx}, ${dy}`;
      const before = await size();
      const short = await go("j", "basket");
      assert.ok(short.height < before.height - 60, `${short.height} px of a short note`);
      await pull(short, dx, dy);
      const after = await go("k", "store");
      near(after.height, before.height, `the height, ${what}`);
      near(after.width, before.width - dx, `the width, ${what}`);
    }
    await change(page, "viewer.note_card_width");
    await page.waitForFunction(() => {
      const { offsetWidth } = document.querySelector(".noteFrame");
      return offsetWidth === document.querySelector(".noteSlot").offsetWidth - 5;
    });
  }
  // One that makes the card lower is kept, for a short note and for one that was cut off,
  // also if that is wider then and ends before the pointer.
  const lower = async (width, height) => {
    const before = await go("j", "basket");
    await pull(before, width, height);
    near((await go("k", "store")).height, before.height + height, "a note made lower");
  };
  await lower(0, -20);
  await change(page, "viewer.note_card_height", 25);
  await page.waitForFunction(() => document.querySelector(".noteFrame").offsetHeight === 180);
  await lower(-300, -10);
  await change(page, "viewer.note_card_width");
  await change(page, "viewer.note_card_height");
}

// The closed bar is one button. Open, the note is a pane that stays where it was put, until
// it is collapsed.
async function movesNote(page, items) {
  const pane = page.locator(".noteFrame");
  const open = page.locator(".noteFrame:has(> .expanded)");
  const title = page.locator(".noteTitle");
  const box = async (at = pane) => {
    await frames(page);
    const { x, y, width, height } = await at.boundingBox();
    return { x, y, width, height };
  };
  const button = (name) => page.getByRole("button", { name, exact: true });
  await page.goto(items[1].url);
  await open.waitFor();
  await page.locator(".code .source").first().waitFor();
  await page.keyboard.press("Shift+n");
  await button("Expand").waitFor();
  // All of it lights up from either end, and the key stays what and where it is.
  const look = () =>
    pane.evaluate((el) => {
      const color = (node, part) => {
        const { color, backgroundColor } = getComputedStyle(node, part);
        return [color, backgroundColor];
      };
      const parts = [...el.querySelectorAll(".note p, button, kbd")];
      return [color(el, "::before"), ...parts.map((node) => color(node))];
    });
  const closed = await box();
  const looks = [];
  for (const x of [closed.x + 30, closed.x + closed.width - 30]) {
    await page.mouse.move(closed.x + closed.width / 2, 600);
    await frames(page);
    looks.push(await look());
    await page.mouse.move(x, closed.y + 15);
    await frames(page);
    looks.push(await look());
  }
  const [rest, left, again, right] = looks;
  assert.notDeepEqual(left, rest);
  assert.deepEqual([right, again], [left, rest]);
  const key = page.locator(".noteFrame kbd");
  const [hint, at] = [await key.textContent(), await box(key)];
  await page.keyboard.press("Shift+n");
  const home = await box(open);
  assert.deepEqual([await key.textContent(), await box(key)], [hint, at]);

  // The title bar moves it from the first pixel on, and stops at the window's bars.
  const grip = await box(title);
  const from = [grip.x + 40, grip.y + 8];
  await page.mouse.move(...from);
  await page.mouse.down();
  for (const [dx, dy] of [
    [-1, 0],
    [-200, 90],
  ]) {
    await page.mouse.move(from[0] + dx, from[1] + dy);
    assert.deepEqual(await box(), { ...home, x: home.x + dx, y: home.y + dy });
  }
  await page.mouse.move(0, 720);
  await page.mouse.up();
  const low = await box();
  const room = await box(page.locator(".workspace"));
  assert.ok(low.x < 10 && low.y > home.y + 200, JSON.stringify(low));
  assert.ok(low.y + low.height <= room.y + room.height, JSON.stringify(low));
  // It has its own width, also where its place in the bar has another.
  await page.setViewportSize({ width: 700, height: 720 });
  assert.deepEqual(await box(), low);
  await page.setViewportSize({ width: 1280, height: 720 });
  // Escape takes a move back. The far corner follows the pointer, and the one across from
  // it stands still.
  const corner = [low.x + low.width - 1, low.y + 1];
  for (const taken of [true, false]) {
    await page.mouse.move(...corner);
    await page.mouse.down();
    await page.mouse.move(corner[0] + 120, corner[1] - 50);
    const now = await box();
    assert.ok(Math.abs(now.width - low.width - 120) <= 1, JSON.stringify(now));
    assert.ok(Math.abs(now.y - low.y + 50) <= 1, JSON.stringify(now));
    assert.ok(Math.abs(now.y + now.height - low.y - low.height) <= 1, JSON.stringify(now));
    if (taken) await page.keyboard.press("Escape");
    await page.mouse.up();
    if (taken) assert.deepEqual(await box(), low);
  }
  // Its text can be marked, and the code beside it can be used. It stays open.
  const word = open.locator("p").first();
  await word.dblclick({ position: { x: 10, y: 8 } });
  assert.equal(await page.evaluate(() => getSelection().toString().trim()), "The");
  const row = page.locator(".code .row").filter({ hasText: "line 84" });
  await row.click({ position: { x: 300, y: 5 } });
  await page.locator(".code .row.active").filter({ hasText: "line 84" }).waitFor();
  // Low enough for the note to scroll.
  await change(page, "viewer.note_card_height", 25);
  await page.waitForFunction(() => document.querySelector(".noteFrame").offsetHeight === 180);
  const put = await box(open);
  // The next entry shows its note there, also one line of it. The pointer is on neither
  // the code nor the note.
  await page.mouse.move(8, 8);
  await page.keyboard.press("k");
  await open.getByText("One line.").waitFor();
  const short = await box();
  assert.deepEqual([short.x, short.y, short.width], [put.x, put.y, put.width]);
  await page.keyboard.press("j");
  await open.getByText("The scale is read").first().waitFor();
  assert.deepEqual(await box(), put);
  // The page keys are for the code still.
  const active = page.locator('.code[aria-label="store/count.txt"] .row.active');
  await active.filter({ hasText: "measured" }).waitFor();
  await page.keyboard.press("PageDown");
  await active.filter({ hasNotText: "measured" }).waitFor();
  assert.equal(await open.locator(".note").evaluate((el) => el.scrollTop), 0);
  // It stays in a smaller window, and is back where it was in the larger one.
  await page.setViewportSize({ width: 620, height: 400 });
  const small = await box();
  const less = await box(page.locator(".workspace"));
  assert.ok(small.y >= less.y && small.x + small.width <= 620, JSON.stringify(small));
  assert.ok(small.y + small.height <= less.y + less.height, JSON.stringify(small));
  await page.setViewportSize({ width: 1280, height: 720 });
  assert.deepEqual(await box(), put);
  // Find leaves it alone there. Collapsed, it is in the bar, and opens at the top right.
  await page.keyboard.press("Control+f");
  await page.locator(".findBar").waitFor();
  assert.equal(await open.count(), 1);
  await page.keyboard.press("Escape");
  await button("Collapse").click();
  await button("Expand").waitFor();
  assert.deepEqual(await box(), closed);
  await page.keyboard.press("Shift+n");
  const last = await box(open);
  assert.ok(Math.abs(last.x + last.width - home.x - home.width) < 1 && last.y === home.y);
  for (const name of ["Resize the note height", "Resize the note width"])
    await page.getByRole("separator", { name }).dblclick();
  assert.deepEqual(await box(), home);
}
