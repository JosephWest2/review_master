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
  commit();
  put("guide.md", `${guide("ten")}The end.\n`);
  put("late.md", "# Late\n\nPlums\n");
  put("new.md", "# New\n");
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
    { id: "html", path: "guide.md", lines: [[3, 5]] },
    { id: "before", path: "guide.md", lines: [[7, 8]], base_lines: [[3, 3]] },
    { id: "gone", path: "old.md" },
    { id: "new", path: "new.md" },
    { id: "late", path: "late.md" },
    { id: "comment", path: "guide.md", lines: [[6, 6]] },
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
  const change = page.locator(".code .row.active").filter({ hasText: /Pick (two|ten) pears/ });
  await page.getByRole("button", { name: "Show changes" }).click();
  await change.waitFor();
  await press("Alt+ArrowLeft");
  await doc.waitFor();
  // The next change is one of this file, and then of the next file.
  await changeAndRead(page, { "viewer.after_last_change": "next_file" });
  await press("Alt+ArrowDown");
  await change.waitFor();
  await press("Alt+ArrowDown");
  await page.locator(".code .row.active").filter({ hasText: "The end." }).waitFor();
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
  const locations = JSON.stringify([{ path: "late.md", lines: [3, 3], quote: "Plums" }]);
  execFileSync(rvw, ["show", "--review", review_id, "--locations", locations], options);
  await doc.locator(".md-range").filter({ hasText: "Plums" }).waitFor();

  // From the source it is checked off at once.
  await open("comment");
  await source("guide.md");
  await press("x");
  await saved(read, 1);

  // An entry is not checked off from a page without all of its lines.
  await open("html");
  await source("guide.md");
  await press("m");
  await doc.waitFor();
  await press("x");
  await page.getByText("Showing the lines of this entry. Check again once read.").waitFor();
  await source("guide.md");
  assert.equal(read(), 1);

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
