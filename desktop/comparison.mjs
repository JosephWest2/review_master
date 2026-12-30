import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { change, saved } from "./installation.mjs";
import { comparison, whole } from "./responses.mjs";

export async function reviewComparison(page, repo, agent, path) {
  const write = (text) => writeFileSync(join(repo, path), `${text}\n`);
  write("first snapshot");
  const { review_id, url } = agent("submit", {
    repo,
    head: "WORKTREE",
    mode: "non_blocking",
    title: "Compare snapshots",
    items: [{ path }],
  });
  for (const text of ["second snapshot", "third snapshot"]) {
    write(text);
    agent("revise", { review_id, head: "WORKTREE", notes: text });
  }
  write("live edit");
  const button = (name) => page.getByRole("button", { name, exact: true });
  const source = (text) => page.locator(".code .source").filter({ hasText: text }).first();
  const pick = async (side, name) => {
    await button(side).click();
    await page.locator(".picker button").filter({ hasText: name }).first().click();
  };
  const compare = (name) => pick("Compare with", name);
  await page.goto(url);
  await change(page, "viewer.revisions_in_bar", true);
  await page.getByLabel("Revision", { exact: true }).waitFor();
  await source("third snapshot").waitFor();
  await pick("At", "Working tree");
  await source("live edit").waitFor();
  await compare("Revision 1");
  await source("first snapshot").waitFor();
  await button("Compare with").click();
  const selected = page.locator(".picker .chosen");
  await page.locator('.picker [title="refs/heads/main"]').waitFor();
  assert.match(await selected.textContent(), /●.*Revision 1/);
  await page.keyboard.press("ArrowUp");
  assert.match(await selected.textContent(), /None/);
  await page.keyboard.press("ArrowDown");
  assert.match(await selected.textContent(), /Revision 1/);
  await page.keyboard.press("Enter");
  await page.locator(".picker").waitFor({ state: "hidden" });
  assert.ok(await source("live edit").isVisible(), await page.locator(".code").textContent());
  assert.equal(await source("third snapshot").count(), 0);
  assert.equal((await button("At").textContent()).trim(), "Working tree main");
  const field = page.getByLabel("Search branches, tags or commits");
  // The refs will insert branches between Working tree and Revision 2.
  const release = Promise.withResolvers();
  // The tip of a picker asks for refs too, when the pointer rests on it.
  const hold = async (route) => {
    if (!route.request().postDataJSON().details) await release.promise;
    await route.continue();
  };
  await page.route("**/owner/refs", hold);
  try {
    await button("Compare with").click();
    // Until they are there, only an exact name comes before the text itself.
    await page.keyboard.type("REVISION 1");
    assert.match(await selected.textContent(), /Revision 1/);
    await field.fill("Revision");
    assert.equal(await selected.getAttribute("title"), "Revision");
    await field.fill("");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowDown");
    assert.match(await selected.textContent(), /Revision 2/);
  } finally {
    release.resolve();
  }
  await page.locator('.picker [title="refs/heads/main"]').waitFor();
  await page.unroute("**/owner/refs", hold);
  assert.match(await selected.textContent(), /Revision 2/);
  await page.keyboard.press("Enter");
  await source("second snapshot").waitFor();
  // A part of its name finds a revision, in any case.
  await button("Compare with").click();
  await page.locator('.picker [title="refs/heads/main"]').waitFor();
  await page.keyboard.type("ision 1");
  assert.match(await selected.textContent(), /Revision 1/);
  await page.keyboard.press("Enter");
  await source("first snapshot").waitFor();
  // The exact name of a branch comes before Revision 1, also where that is
  // chosen, and the highlighted row is the one that Enter takes.
  execFileSync("git", ["branch", "1", "main"], { cwd: repo });
  await button("Compare with").click();
  const branch = page.locator('.picker [title="refs/heads/1"]');
  await branch.waitFor();
  await page.keyboard.type("1");
  assert.equal(await selected.getAttribute("title"), "refs/heads/1");
  await page.keyboard.press("Enter");
  await comparison(page).getByText("1", { exact: true }).waitFor();
  execFileSync("git", ["branch", "-D", "1"], { cwd: repo });
  // A remote branch is found by its name, before a local one that contains it.
  // Without such a remote branch the text goes to Git.
  const refs = [
    "refs/remotes/origin/main",
    "refs/heads/merge-origin/main",
    "refs/remotes/origin/ABC-1",
    "refs/remotes/origin/HEAD",
    "refs/tags/release/0",
    ...Array.from({ length: 230 }, (_, i) => `refs/heads/release/${i}`),
  ];
  const update = (command, end) =>
    execFileSync("git", ["update-ref", "--stdin"], {
      cwd: repo,
      input: refs.map((ref) => `${command} ${ref}${end}\n`).join(""),
    });
  update("create", " main");
  // This name at the end says that others were too many to list. The menu says so
  // where a person sees it, above the rows that scroll.
  const partial = async (route) => {
    const response = await route.fetch();
    const names = await response.json();
    const json = Array.isArray(names) ? [...names, "refs/tags/.."] : names;
    await route.fulfill({ response, json });
  };
  await page.route("**/owner/refs", partial);
  await button("Compare with").click();
  await page.locator('.picker [title="refs/heads/main"]').waitFor();
  await page.unroute("**/owner/refs", partial);
  const told = page.getByText("There are too many names. Only the local branches are listed.");
  assert.ok(
    await told.evaluate((el) => {
      const box = el.getBoundingClientRect();
      const at = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
      const { scrollHeight, clientHeight } = document.querySelector(".picker .choices");
      return at === el && el.scrollWidth <= el.clientWidth && scrollHeight > clientHeight;
    }),
  );
  await field.fill("..");
  assert.equal(await page.locator('.picker [title="refs/tags/.."]').count(), 0);
  assert.equal(await page.locator('.picker [title^="refs/remotes/"]').count(), 0);
  for (const [text, first] of [
    ["gin/main", "gin/main"],
    ["origin/main", refs[0]],
    // To Git a remote alone is its main branch.
    ["origin", "refs/remotes/origin/HEAD"],
    ["head", "HEAD"],
  ]) {
    await field.fill(text);
    assert.equal(await selected.getAttribute("title"), first);
  }
  // Many branches leave room for the revisions.
  await field.fill("re");
  const rows = page.locator(".picker .choices button");
  assert.equal(await rows.filter({ hasText: "release/" }).count(), 200);
  await rows.filter({ hasText: "Revision 2" }).waitFor();
  // Two of one name say which they are.
  await field.fill("release/0");
  await rows.filter({ hasText: /tags\/release\/0$/ }).waitFor();
  await rows.filter({ hasText: /heads\/release\/0$/ }).waitFor();
  await field.fill("origin/main");
  await page.keyboard.press("Enter");
  await comparison(page).getByText("origin/main", { exact: true }).waitFor();
  update("delete", "");
  await compare("Revision 1");
  await source("first snapshot").waitFor();
  await compare("Revision 2");
  await source("second snapshot").waitFor();
  assert.ok(await source("live edit").isVisible());
  await page.keyboard.press("d");
  await source("second snapshot").waitFor({ state: "hidden" });
  await page.keyboard.press("d");
  await source("second snapshot").waitFor();
  assert.ok(await source("live edit").isVisible());
  assert.equal((await button("Compare with").textContent()).trim(), "Revision 2");
  write("later edit");
  await button("Reload").click({ timeout: 12000 });
  await source("later edit").waitFor();
  assert.ok(await source("second snapshot").isVisible());
  const title = page.locator(".blurbTitle b");
  for (const text of ["second snapshot", "later edit"]) {
    await source(text).hover();
    await page.keyboard.press("c");
    const field = page.locator(".blurb textarea");
    const side = text === "later edit" ? "head" : "base";
    assert.equal(await title.textContent(), `${path} · ${side} line 1`);
    await field.fill(text);
    await field.press("Control+Enter");
    await field.waitFor({ state: "detached" });
  }
  const threads = agent("wait", { reviews: [review_id] })
    .events.filter((e) => e.type === "thread.created")
    .map((e) => e.thread);
  assert.deepEqual(
    threads.map((t) => [t.revision, t.original.quote]),
    [
      [2, "second snapshot"],
      [3, "later edit"],
    ],
  );
  // The live text is outside the review. Its discussion and the agent name
  // the place the editor did.
  const { data, source: written } = threads[1].original;
  assert.equal(data, null);
  assert.deepEqual([written.path, written.side, written.lines], [path, "head", [1, 1]]);
  await page.getByRole("button", { name: /^Feedback/ }).click();
  await page.getByRole("option").filter({ hasText: "Outside the review" }).click();
  await page.locator(".threadState").getByText("Outside the review · Working tree").waitFor();
  assert.equal(await title.textContent(), `${path} · head line 1`);
  await page.locator(".threadLog pre").getByText("later edit").waitFor();
  await page.keyboard.press("Escape");
  await page.locator(".items input").click();
  await page.locator(".progress").filter({ hasText: "1/1" }).waitFor();
  await saved(() => agent("status", { review_id }).review.items.read, 1);
  await pick("At", "main");
  await source("new value").waitFor();
  assert.ok(await source("second snapshot").isVisible());
  assert.equal((await button("Compare with").textContent()).trim(), "Revision 2");
  await compare("Revision 1");
  await source("first snapshot").waitFor();
  assert.ok(await source("new value").isVisible());
  await compare("Working tree");
  await source("later edit").waitFor();
  assert.ok(await source("new value").isVisible());
  await page.keyboard.press("d");
  await source("later edit").waitFor({ state: "hidden" });
  await whole(page).click();
  await source("third snapshot").waitFor();
  assert.equal((await button("At").textContent()).trim(), "Saved working tree");
  assert.equal(await page.getByLabel("Revision", { exact: true }).inputValue(), "3");
  assert.ok(await page.locator(".items input").isChecked());
  await page.keyboard.press("d");
  await source("later edit").waitFor();
  assert.ok(await source("third snapshot").isVisible());
  await change(page, "viewer.revisions_in_bar");
  agent("withdraw", { review_id });
}
