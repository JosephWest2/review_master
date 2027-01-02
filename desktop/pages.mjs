import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { changeAndRead, saved, change as set } from "./installation.mjs";

// Markdown opens as a page, except where the page lacks what is meant.
export async function markdownPages(page, root, env, rvw) {
  const repo = join(root, "pages");
  const options = { cwd: repo, env: { ...env, RVW_SESSION: "pages" } };
  const git = (...args) => execFileSync("git", args, options);
  const put = (name, text) => writeFileSync(join(repo, name), text);
  const commit = () => {
    git("add", "-A");
    git(
      "-c",
      "user.name=Example",
      "-c",
      "user.email=test@example.invalid",
      "commit",
      "-qm",
      "Pears",
    );
  };
  const guide = (count) =>
    `# Pears\n\nPick ${count} pears.\n\n<!-- Weigh\nthem. -->\n\n- Wash\n  - Dry\n- Sell\n\n` +
    "Some words.\n\n".repeat(60);
  mkdirSync(repo);
  git("init", "-q", "-b", "main");
  put("guide.md", guide("two"));
  put("late.md", "# Late\n\nApples\n");
  put("old.md", "# Old\n");
  put("mixed.md", "# Plums\n\n<p>Weigh once.</p>\n\nWash.\n");
  commit();
  put("guide.md", `${guide("ten")}The end.\n`);
  put("late.md", "# Late\n\nPlums\n\n<p>Rinse them.</p>\n");
  put("new.md", "# New\n");
  put("mixed.md", "# Figs\n\n<p>Weigh twice.</p>\n\nWash.\n");
  unlinkSync(join(repo, "old.md"));
  commit();
  const items = [
    {
      id: "text",
      path: "guide.md",
      lines: [
        [9, 10],
        [12, 12],
      ],
    },
    { id: "html", path: "guide.md", lines: [[4, 7]] },
    { id: "before", path: "guide.md", lines: [[7, 8]], base_lines: [[3, 3]] },
    { id: "gone", path: "old.md" },
    { id: "new", path: "new.md" },
    { id: "late", path: "late.md" },
    { id: "mixed", path: "mixed.md", lines: [[2, 5]] },
  ];
  const submit = ["submit", "--json", "--input", "-"];
  const input = { repo, base: "HEAD~", head: "HEAD", mode: "non_blocking", items };
  const review = JSON.parse(
    execFileSync(rvw, submit, { ...options, input: JSON.stringify(input) }),
  );
  const { review_id } = review;
  const read = () =>
    JSON.parse(
      execFileSync(rvw, ["status", "--json", "--input", "-"], {
        ...options,
        input: JSON.stringify({ review_id }),
      }),
    ).review.items.read;

  const doc = page.locator(".document");
  const press = (key) => page.keyboard.press(key);
  const open = (id) => page.locator(`[data-item="${id}"] .itemLink`).click();
  const source = (path) => page.locator(`.code[aria-label="${path}"] .source`).first().waitFor();
  const banner = (text) => page.locator(".mainPane .banner").filter({ hasText: text }).waitFor();
  const marked = () =>
    doc.locator(".md-range").evaluateAll((all) => all.map((el) => el.dataset.lines));

  // The lines of an entry are marked, and the file does not look unchanged.
  await page.goto(review.items[0].url);
  await doc.getByText("Pick ten pears.").waitFor();
  await banner("Changed in this comparison");
  assert.deepEqual(await marked(), ["9-9", "10-11", "12-12"]);
  // The next change is the next one from there, then of the next file.
  const at = (text) => page.locator(".code .row.active").filter({ hasText: text }).waitFor();
  const back = async () => {
    await press("Alt+ArrowLeft");
    await doc.waitFor();
  };
  await changeAndRead(page, { "viewer.after_last_change": "next_file" });
  await page.getByRole("button", { name: "Show changes" }).click();
  await at("The end.");
  await back();
  await press("Alt+ArrowUp");
  await at(/Pick (two|ten) pears/);
  await back();
  await press("Alt+ArrowDown");
  await at("The end.");
  await press("Alt+ArrowDown");
  await source("late.md");

  for (const [id, path] of [
    ["html", "guide.md"],
    ["gone", "old.md"],
    ["before", "guide.md"],
  ]) {
    await open(id);
    await source(path);
    assert.equal(await doc.count(), 0, id);
  }
  // Neither old lines nor the rest of the list are marked.
  await press("m");
  await doc.waitFor();
  assert.deepEqual(await marked(), ["8-9"]);
  await open("new");
  await doc.getByText("New").waitFor();
  await banner("Added in this comparison");

  // What an agent points at is marked in an entry for the whole file too.
  await open("late");
  await doc.getByText("Plums").waitFor();
  assert.deepEqual(await marked(), []);
  // Its page names what it lacks of the whole file, and that is enough to check it off.
  await banner("Not on this page: line 5");
  await press("x");
  await saved(read, 1);
  // Above the first change a step stops and says so, where the setting has it.
  await changeAndRead(page, { "viewer.after_last_change": "stop" });
  await open("late");
  await doc.getByText("Plums").waitFor();
  await press("Alt+ArrowUp");
  await page.getByText("No earlier change in this file").waitFor();
  await open("late");
  await doc.getByText("Plums").waitFor();
  const locations = JSON.stringify([{ path: "late.md", lines: [3, 3], quote: "Plums" }]);
  execFileSync(rvw, ["show", "--review", review_id, "--locations", locations], options);
  await doc.locator(".md-range").filter({ hasText: "Plums" }).waitFor();

  // A page says what it lacks, all in one line.
  const anchor = { path: "mixed.md", side: "head", lines: [5, 5] };
  const thread = { review_id, revision: 1, anchor, body: "How dry?" };
  execFileSync(rvw, ["thread", "start", "--input", "-"], {
    ...options,
    input: JSON.stringify(thread),
  });
  const show = (name) => page.getByRole("button", { name, exact: true }).click();
  await open("mixed");
  await banner(/Changed in this .*Not on this page: line 3.*1 open discussion/);
  assert.equal(await page.locator(".mainPane .banner").count(), 1);
  assert.deepEqual(await marked(), ["5-5"]);
  await show("Show");
  await at("Weigh twice.");
  await back();
  // An agent can point at just those lines, which the page cannot show.
  const missing = JSON.stringify([
    { path: "mixed.md", lines: [3, 3], quote: "<p>Weigh twice.</p>" },
  ]);
  execFileSync(rvw, ["show", "--review", review_id, "--locations", missing], options);
  await at("Weigh twice.");
  await open("mixed");
  await doc.waitFor();
  // The change at the top of the page counts.
  await show("Show changes");
  await at(/Plums|Figs/);
  await back();
  await show("Open");
  await page.locator(".blurb").getByText("How dry?").waitFor();
  await source("mixed.md");
  await press("Escape");

  // An entry is not checked off from a page without all of its text.
  await open("mixed");
  await doc.getByText("Wash.").waitFor();
  await press("x");
  await page.getByText("Showing the lines of this entry. Check again once read.").waitFor();
  await source("mixed.md");
  assert.equal(read(), 1);
  await press("x");
  await saved(read, 2);

  await set(page, "viewer.markdown", "automatic");
  await page.goto("about:blank");
  await page.goto(review.items[4].url);
  await doc.getByText("New").waitFor();
  await page.goto("about:blank");
  await page.goto(review.items[0].url);
  await source("guide.md");
  await set(page, "viewer.markdown", "rendered");
  await changeAndRead(page, { "viewer.after_last_change": "usual" });
  execFileSync(rvw, ["withdraw", review_id], options);
}
