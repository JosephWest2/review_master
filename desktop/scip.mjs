import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { gzipSync } from "node:zlib";
import { stallFileLinks } from "./documentation.mjs";
import { atTheName, closeSecond, moveToName, point, rowKeys } from "./navigation.mjs";
import { liveBody, routesApply, settles, whole } from "./responses.mjs";

// Small wire fixture independent of the reader's decoder. The two identically
// named exports are deliberately impossible to distinguish from obj's type.
function number(n) {
  return n < 128 ? [n] : [(n % 128) + 128, ...number(Math.floor(n / 128))];
}
function field(tag, value) {
  if (typeof value === "number") return [tag * 8, ...number(value)];
  const bytes = typeof value === "string" ? Buffer.from(value) : value;
  return [tag * 8 + 2, ...number(bytes.length), ...bytes];
}
const file = (path, ...parts) => field(2, [...field(1, path), ...field(6, 2), ...parts.flat()]);
const occurrence = (line, start, end, symbol, definition = false) =>
  field(2, [...field(1, [line, start, end]), ...field(2, symbol), ...field(3, Number(definition))]);
/** An index with one definition, at the first word of the file. */
export const exampleIndex = (path) => Buffer.from(file(path, occurrence(0, 0, 3, "local 1", true)));
const symbol = (id, name, form, help) => [
  ...field(1, id),
  ...field(6, name),
  ...field(7, field(5, form)),
  ...field(3, help),
];

function index(destination) {
  const id = "test npm example 1.0 find().";
  const remote = "test npm external 2.1 remote().";
  // As scip-python writes a comment, after the signature and a line.
  const help =
    '```ts\nfind(): Item\n```\n\n---\n\n\nFinds the **current** item, e.g. "one". It looks in the cache first.';
  // The second line is as an overloaded Python function has it.
  const forms = "find(): Item\ndef find(n: int) -> Item:";
  return Buffer.from([
    ...field(1, field(2, field(1, "example"))),
    ...file("main.ts", occurrence(5, 6, 10, id), occurrence(7, 0, 6, remote)),
    ...file(
      destination,
      occurrence(0, 16, 20, id, true),
      occurrence(destination === "extra.ts" ? 2 : 1, 3, 7, id),
      field(3, symbol(id, "find", forms, help)),
    ),
    ...field(
      3,
      symbol(remote, "remote", "remote(): Promise<void>", "Sends work to another process."),
    ),
  ]);
}

// Keep the same symbol and definition but vary the positions on the first
// page. An offset from one attachment must never be used in the other.
// With no skip the export omits uses.ts, so its uses come from the parser.
function computeIndex(skip) {
  const id = "test npm example 1.0 compute().";
  const start = "  /* 🍐 */ math.".length;
  return Buffer.from([
    ...field(1, field(2, field(1, "example"))),
    ...file("main.ts", occurrence(4, start, start + 7, id)),
    ...file("lib.ts", occurrence(2, 16, 23, id, true)),
    ...(skip === undefined
      ? []
      : file(
          "uses.ts",
          ...Array.from({ length: 67 - skip }, (_, i) => occurrence(1 + i + skip, 0, 7, id)),
        )),
  ]);
}

const paint = (page) =>
  page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));

// Hold the real reply from one request while another command runs.
async function delayReply(page, action, match, start, during) {
  const endpoint = `/owner/${action}`;
  const pattern = `**${endpoint}`;
  const matches = (req) => req.url().endsWith(endpoint) && match(req.postDataJSON());
  const release = Promise.withResolvers();
  const ready = Promise.withResolvers();
  let held;
  const hold = async (route) => {
    if (held || !matches(route.request())) return route.continue();
    held = route.request();
    ready.resolve(route.fetch());
    await release.promise;
    await route.fulfill({ response: await ready.promise });
  };
  await page.route(pattern, hold);
  try {
    const requested = page.waitForRequest(matches);
    await start();
    await requested;
    await ready.promise;
    await during();
    const arrived = page.waitForResponse((res) => res.request() === held);
    release.resolve();
    const response = await arrived;
    // The reader drops the rest of a stream of rows, and Playwright can then wait
    // for its end for ever. The answer to a later request comes after that body.
    if (action === "file_rows") await page.evaluate(() => fetch("/").then((r) => r.text()));
    else await response.finished();
    await paint(page);
  } finally {
    release.resolve();
    await page.unroute(pattern, hold);
  }
}

// Tell a key that never arrived from one with no name to act on, such as after
// the desktop's own pointer crossed the window.
async function explained(page, key, steps) {
  await page.evaluate(() => {
    const seen = [];
    const stop = new AbortController();
    window.explain = () => {
      stop.abort();
      return seen.slice(-20);
    };
    const note = (e) =>
      seen.push(
        [e.type, e.key, e.clientX, e.clientY, e.target.className]
          .filter((part) => part !== undefined)
          .join(" "),
      );
    for (const type of ["pointermove", "pointerout", "keydown", "blur", "resize"])
      addEventListener(type, note, { capture: true, signal: stop.signal });
  });
  try {
    await steps();
  } catch (cause) {
    const read = page.evaluate(() => ({
      events: window.explain(),
      name: CSS.highlights.get("follow")?.values().next().value?.toString(),
      focus: [document.hasFocus(), document.activeElement?.className],
      open: Array.from(
        document.querySelectorAll(
          ".signature, .usagePanel, .secondPane, .banner, dialog[open], footer",
        ),
        (node) => `${node.className || node.localName}: ${node.textContent.slice(0, 160)}`,
      ),
    }));
    const state = await read.catch(String);
    throw Error(`${key} failed: ${cause.message}\n${JSON.stringify(state, null, 1)}`, { cause });
  }
  await page.evaluate(() => window.explain());
}

async function changeDuringLookup(page, attach) {
  // Deliver the old lookup only after the reader has received the new
  // attachment. Where used should retry, and the second pane must not open old rows.
  for (const [key, current, next] of [
    ["w", "more.ts", "extra.ts"],
    ["v", "extra.ts", "more.ts"],
  ]) {
    await explained(page, key, async () => {
      await point(page, "obj.find", "find");
      await page
        .locator(".signature")
        .filter({ hasText: `${current} · 1` })
        .waitFor();
      await delayReply(
        page,
        key === "w" ? "navigation" : "file_rows",
        (input) =>
          key === "w" ? input.action === "references" : input.path === current && input.navigation,
        () => page.keyboard.press(key),
        async () => {
          const updated = page.waitForResponse(
            async (res) =>
              res.url().endsWith("/owner/navigation") &&
              res.request().postDataJSON().side === "head" &&
              (await liveBody(res))?.links?.some((l) => l.answer.target?.path === next),
          );
          attach("HEAD", next);
          await updated;
          await paint(page);
        },
      );
      if (key === "w") {
        await page.locator(".usageFile").filter({ hasText: next }).waitFor();
        await page.keyboard.press("Escape");
      } else assert.equal(await page.locator(".secondPane").count(), 0);
    });
  }
}

// Where used can arrive before the viewer has received any file links.
// Its first page already belongs to the attachment that answered it.
async function earlyUses(page, review, run) {
  const script = await stallFileLinks(page);
  const release = Promise.withResolvers();
  const pattern = "**/owner/navigation";
  const hold = async (route) => {
    const { action, side } = route.request().postDataJSON();
    if (action === "links" && side === "head") await release.promise;
    await route.continue();
  };
  await page.route(pattern, hold);
  try {
    await page.goto(review.items[0].url);
    await moveToName(page, "math.compute", "compute", "head");
    await page.keyboard.press("w");
    const panel = page.locator(".usagePanel");
    await panel.getByRole("button", { name: "More uses" }).waitFor();
    assert.equal(await panel.locator(".locationCount").textContent(), "64+");
    await panel.locator(".results button").first().hover();
    await page.keyboard.press("v");
    const second = page.locator(".secondPane");
    await second.waitFor();
    run("detach", "HEAD");
    release.resolve();
    await panel.waitFor({ state: "hidden" });
    // The code in it is still that code.
    assert.equal(await second.count(), 1);
    await page.keyboard.press("q");
  } finally {
    release.resolve();
    await page.unroute(pattern, hold);
    await script.dispose();
  }
}

async function attachmentChanges(page, review, path, run) {
  const publish = (skip) => {
    writeFileSync(path, computeIndex(skip));
    assert.equal(run("attach", "HEAD", path).occurrences, 69 - skip);
  };
  publish(0);
  await earlyUses(page, review, run);
  const choices = page.locator(".definitionPanel button.candidateRow");
  const pin = async () => {
    await point(page, "obj.pick", "pick");
    await page.keyboard.press("g");
    await choices.nth(6).waitFor();
  };
  // The first events response may arrive after the reader already loaded
  // the current attachment and pinned a list for an uncovered name.
  publish(0);
  const events = "**/owner/events";
  const release = Promise.withResolvers();
  const first = async (route) => {
    if (route.request().postDataJSON().version === undefined) await release.promise;
    await route.continue();
  };
  await page.route(events, first);
  try {
    await page.goto(review.items[0].url);
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
    await pin();
    const resumed = page.waitForRequest(
      (req) => req.url().endsWith("/owner/events") && req.postDataJSON().indexes > 0,
    );
    release.resolve();
    await resumed;
    assert.equal(await choices.count(), 7, "catching up on earlier changes dismissed Go");
    await page.keyboard.press("Escape");
  } finally {
    release.resolve();
    await page.unroute(events, first);
  }
  const panel = page.locator(".usagePanel");
  const more = panel.getByRole("button", { name: "More uses" });
  const count = panel.locator(".locationCount");
  const settled = settles(page, "/owner/navigation");
  await oneIndex(page, more, panel);
  for (const change of ["none", "replace", "detach"]) {
    await point(page, "math.compute", "compute");
    await page.locator(".signature .provenance").getByText("Definition", { exact: true }).waitFor();
    const showUses = async () => {
      await page.keyboard.press("w");
      await more.waitFor();
      assert.equal(await count.textContent(), "64+");
    };
    if (change === "none") {
      // The new list can also arrive *before* the updated file links.
      // Receiving the same attachment again must keep this list open.
      await delayReply(
        page,
        "navigation",
        (input) => input.action === "links" && input.side === "head",
        () => publish(0),
        showUses,
      );
      assert.equal(await more.count(), 1);
      // Close while More is in flight. Its page belongs to the earlier
      // list, even when another name is pinned in the meantime.
      await delayReply(
        page,
        "navigation",
        (input) => input.offset === 64,
        () => more.click(),
        async () => {
          await page.keyboard.press("Escape");
          await pin();
        },
      );
      assert.equal(await choices.count(), 7);
    } else {
      await showUses();
      if (change === "replace") publish(3);
      else run("detach", "HEAD");
      await panel.waitFor({ state: "hidden" });
      await pin();
    }
    // By its name. Lists that a change closes can come in either order.
    const recall = async () => {
      const lists = page.getByRole("combobox", { name: "Earlier lists" });
      const uses = lists.locator("option").filter({ hasText: "Where used · compute" }).first();
      await lists.selectOption(await uses.getAttribute("value"));
    };
    if (change === "none") {
      await recall();
      await panel.getByText("68", { exact: true }).waitFor();
    } else {
      // Its rows are of the old index. More uses can find that out first.
      const answer = Promise.withResolvers();
      const hold = async (route) => {
        const { action } = route.request().postDataJSON();
        if (action === "attached" || action === "links") await answer.promise;
        await route.continue();
      };
      // The links of the new index would tell of it too. A late event has them
      // read again.
      await settled();
      await page.route("**/owner/navigation", hold);
      await recall();
      await more.click();
      await panel.getByText("Index changed. Run Where used again.").waitFor();
      assert.equal(await count.textContent(), "64");
      assert.equal(await more.count(), 0);
      answer.resolve();
      await page.unroute("**/owner/navigation", hold);
      await page.keyboard.press("Escape");
      await recall();
      await page.getByText("The index changed. Look up compute again.").waitFor();
      assert.equal(await panel.count(), 0);
    }
    await page.keyboard.press("Escape");
  }
  await partialUses(page, path, run);
}

// A list opened while the parser's index was being built takes its next page
// from the first index after that, and none from another one.
async function oneIndex(page, more, panel) {
  const pattern = "**/owner/navigation";
  const parser = { 0: "pending", 64: "without-0a", 68: "without-0b" };
  const answer = async (route) => {
    const { action, offset } = route.request().postDataJSON();
    if (action !== "references") return route.continue();
    const response = await route.fetch();
    const json = await response.json();
    json.attachment += `:${parser[offset]}`;
    json.answer.truncated = true;
    await route.fulfill({ response, json });
  };
  await page.route(pattern, answer);
  try {
    await point(page, "math.compute", "compute");
    await page.locator(".signature .provenance").getByText("Definition", { exact: true }).waitFor();
    await page.keyboard.press("w");
    await more.click();
    await panel.locator(".locationCount").getByText("68+", { exact: true }).waitFor();
    await more.click();
    await panel.getByText("Index changed. Run Where used again.").waitFor();
  } finally {
    await page.unroute(pattern, answer);
    await page.keyboard.press("Escape");
  }
}

// The parser's uses in files an export omits stay marked as possible, row by
// row, after the index's exact uses. A list of only one kind needs no marks.
async function partialUses(page, path, run) {
  writeFileSync(path, computeIndex());
  assert.equal(run("attach", "HEAD", path).occurrences, 2);
  const panel = page.locator(".usagePanel");
  const rows = (file) => panel.locator(`.results button[aria-label^="${file} · "]`);
  await point(page, "math.compute", "compute");
  await page.locator(".signature .provenance").getByText("Definition", { exact: true }).waitFor();
  await page.keyboard.press("w");
  await panel.getByRole("button", { name: "More uses" }).click();
  await rows("uses.ts").first().waitFor();
  assert.doesNotMatch(await rows("main.ts").first().textContent(), /Possible uses/);
  // The definition is no use, as in the parser's list below.
  assert.equal(await rows("lib.ts").count(), 0);
  for (const row of await rows("uses.ts").allTextContents()) assert.match(row, /Possible uses/);
  assert.equal(await panel.locator(".locationHeader .provenance").count(), 0);
  run("detach", "HEAD");
  await panel.waitFor({ state: "hidden" });
  await point(page, "math.compute", "compute");
  await page.keyboard.press("w");
  await panel.locator(".provenance").getByText("Possible uses").waitFor();
  await rows("uses.ts").first().waitFor();
  assert.doesNotMatch(await panel.locator(".results").textContent(), /Possible uses/);
  await page.keyboard.press("Escape");
}

// A partial export names compute but omits lib.ts. Replay the first cold
// answer before the parser has reached that file, then deliver the real one.
async function earlyGo(page, attach) {
  const navigation = "**/owner/navigation";
  const release = Promise.withResolvers();
  let first = true;
  const cold = async (route) => {
    const { action, side, path } = route.request().postDataJSON();
    if (action !== "links" || side !== "base" || path !== "main.ts") return route.continue();
    if (!first) {
      await release.promise;
      return route.continue();
    }
    first = false;
    const response = await route.fetch();
    const batch = await response.json();
    const link = batch.links.find((l) => l.line === 5 && l.answer.target?.path === "lib.ts");
    link.answer = { kind: "external", origin: "partial export" };
    delete link.doc;
    await route.fulfill({ response, json: { ...batch, pending: true } });
  };
  await point(page, "math.compute", "compute", "base");
  await page.locator(".signature").filter({ hasText: "Adds 1" }).waitFor();
  await page.route(navigation, cold);
  try {
    attach("earlier", "extra.ts");
    const card = page.locator(".signature").filter({ hasText: "partial export" });
    await card.waitFor();
    assert.equal(await card.locator(".provenance").textContent(), "Checking…");
    // Exact targets in the same batch are already usable.
    await point(page, "obj.find", "find", "base");
    await page.keyboard.press("v");
    await page.locator(".secondPane").filter({ hasText: "extra.ts" }).waitFor();
    await page.keyboard.press("q");
    await point(page, "math.compute", "compute", "base");
    await card.waitFor();
    await page.keyboard.press("g");
    await paint(page);
    assert.equal(await page.locator(".followMessage").count(), 0);
    release.resolve();
    await page.locator('.code[aria-label="lib.ts"] .row.active[data-active=base]').waitFor();
    assert.match(await page.locator(".banner").textContent(), /base · line 2/);
  } finally {
    release.resolve();
    await page.unroute(navigation, cold);
  }
  await page.goBack();
  await page.locator('.code[aria-label="main.ts"] .row.active[data-active=base]').waitFor();
}

export async function attachedNavigation(page, { repo, review }, cli, root) {
  const path = join(root, "navigation.scip");
  const run = (verb, ...args) => JSON.parse(cli("index", verb, ...args, "--repo", repo));
  const attach = (rev, file) => {
    writeFileSync(path, index(file));
    const result = run("attach", rev, path);
    rmSync(path);
    assert.equal(result.occurrences, 4);
    assert.equal(result.documents, 2);
    assert.equal(result.tool, "example");
  };
  const card = page.locator(".signature");
  const attached = page.locator("footer").getByRole("button", { name: "Indexes · SCIP" });
  const press = (key) => page.keyboard.press(key);
  const requests = [];
  const watch = (req) => {
    if (req.url().endsWith("/owner/navigation")) requests.push(req.postDataJSON().action);
  };
  // A page that is already loaded can send a request past a route that was only
  // just set, and Playwright then never reports it. With one set before the page
  // loads, every later route holds from the start.
  const early = (route) => route.continue();
  await page.route("**/owner/navigation", early);
  await page.goto(review.items[0].url);
  await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
  if (!(await page.locator(".code.split").count())) await press("s");
  await page.locator(".code.split").waitFor();
  await point(page, "obj.find", "find");
  await card.locator(".candidateRow").first().waitFor();
  const top = () => page.locator(".code").evaluate((node) => node.scrollTop);
  const before = await top();
  page.on("request", watch);
  try {
    // Refresh a stationary pointer. Attaching just the head leaves base alone.
    attach("HEAD", "more.ts");
    await card.filter({ hasText: "more.ts · 1" }).waitFor();
    assert.match(await card.textContent(), /find\(\): Item\ndef find\(n: int\)/);
    assert.equal(await card.locator("strong").filter({ hasText: "current" }).count(), 1);
    await attached.waitFor();
    assert.equal(await card.locator(".provenance").textContent(), "Definition");
    assert.doesNotMatch(await card.textContent(), /\bSCIP\b/);
    assert.equal(await top(), before);
    await point(page, "obj.find", "find", "base");
    await card.locator(".candidateRow").first().waitFor();
    await attached.waitFor({ state: "hidden" });
    assert.equal(await card.locator(".candidateRow").count(), 2);
    attach("earlier", "extra.ts");
    await card.filter({ hasText: "extra.ts · 1" }).waitFor();
    await attached.waitFor();
    await press("v");
    await page
      .locator(".secondPane")
      .filter({ hasText: "base · line 1" })
      .filter({ hasText: "extra.ts" })
      .waitFor();
    assert.doesNotMatch(await page.locator(".secondPane").textContent(), /\bSCIP\b/);
    await press("q");
    await page.locator(".secondPane").waitFor({ state: "hidden" });
    const beforeHover = requests.length;
    await point(page, "remote()", "remote");
    await card.filter({ hasText: "Sends work to another process." }).waitFor();
    assert.equal(requests.length, beforeHover, "cached hover made a navigation request");
    assert.equal(await card.locator(".provenance").textContent(), "External");
    assert.doesNotMatch(await card.textContent(), /\bSCIP\b/);
    const unrelated = await point(page, "obj.only", "only");
    await card.locator(".candidateRow").waitFor();
    await point(page, "obj.find", "find");
    await card.filter({ hasText: "more.ts · 1" }).waitFor();
    await press("w");
    const panel = page.locator(".usagePanel").filter({ hasText: /Where used.*find/ });
    const results = panel.locator(".results");
    await results.locator("button").first().waitFor();
    // The other side can answer for the same spelling while head stays pinned.
    await point(page, "obj.find", "find", "base");
    await card.filter({ hasText: "extra.ts · 1" }).waitFor();
    assert.equal(await page.locator(".locations:visible, .signature:visible").count(), 2);
    await point(page, "obj.find", "find");
    await card.waitFor({ state: "hidden" });
    // The declaration stays above its uses, in the same pop-up.
    // It has one signature and the first sentence, and leaves the room to them.
    assert.match(
      await panel.locator(".usageDeclaration").textContent(),
      /^find\(\): Item(?!.*find\(\): Item).*1Finds the current item, e\.g\. "one"\.$/,
    );
    assert.equal(await panel.locator(".locationHeader .provenance").count(), 0);
    assert.doesNotMatch(await panel.textContent(), /\bSCIP\b/);
    await attached.waitFor();
    const uses = await results.locator("button").allTextContents();
    assert.equal(uses.length, 2);
    assert.match(uses[0], /obj\.find\(\)/);
    assert.deepEqual(await results.locator(".usageFile").allTextContents(), ["main.ts", "more.ts"]);
    // A filename heads its group. Only a line number precedes the excerpt.
    const gutters = await results.locator("button").evaluateAll((rows) =>
      rows.map((row) => {
        const box = row.getBoundingClientRect();
        const code = row.querySelector("code").getBoundingClientRect();
        return code.left - box.left;
      }),
    );
    assert.ok(
      gutters.every((gap) => gap > 0 && gap <= 64),
      JSON.stringify(gutters),
    );
    await press("F8");
    const arrived = page.locator(".banner").filter({ hasText: /^Where used · head · line 6\b/ });
    await arrived.waitFor();
    await page.getByRole("button", { name: "Close locations" }).click();
    // Index answers open in the same pop-up as the parser's.
    await point(page, "obj.find", "find");
    await card.filter({ hasText: "more.ts · 1" }).waitFor();
    await press("w");
    await results.locator("button").first().waitFor();
    await atTheName(page, panel);
    // Closing the list while a chosen row is checked again gives up on the row.
    const checks = (req) =>
      req.url().endsWith("/owner/navigation") && req.postDataJSON().action === "references";
    const never = (route) => !checks(route.request()) && route.continue();
    for (const key of ["Enter", "v"]) {
      await page.route("**/owner/navigation", never);
      const row = results.locator("button").first();
      await row.hover();
      await row.focus();
      const asked = page.waitForRequest(checks);
      await press(key);
      await asked;
      const stopped = page.waitForEvent("requestfailed", checks);
      await press("Escape");
      await stopped;
      await panel.waitFor({ state: "hidden" });
      await page.unroute("**/owner/navigation", never);
      assert.equal(await page.locator('.code[aria-label="main.ts"]').count(), 1);
      assert.equal(await page.locator(".secondPane").count(), 0);
      await point(page, "obj.find", "find");
      await card.filter({ hasText: "more.ts · 1" }).waitFor();
      await press("w");
      await results.locator("button").first().waitFor();
    }
    await rowKeys(page, results.locator("button").first(), /main\.ts/, arrived);
    if (await panel.isVisible())
      await page.getByRole("button", { name: "Close locations" }).click();
    await point(page, "obj.find", "find");
    const beforeJump = requests.length;
    await press("g");
    await page.locator('.code[aria-label="more.ts"] .row.active').waitFor();
    assert.match(await page.locator(".banner").textContent(), /^Definition · head · line 1\b/);
    assert.ok(
      requests.slice(beforeJump).includes("definition"),
      "SCIP jumps recheck the attachment",
    );
    await page.goBack();
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
    await point(page, "obj.find", "find");
    await card.filter({ hasText: "more.ts · 1" }).waitFor();
    await changeDuringLookup(page, attach);
    await page.mouse.move(...unrelated);
    await point(page, "obj.find", "find");
    await card.filter({ hasText: "more.ts · 1" }).waitFor();
    run("detach", "HEAD");
    await card.locator(".candidateRow").first().waitFor();
    await attached.waitFor({ state: "hidden" });
    assert.equal(await card.locator(".candidateRow").count(), 2);
    await point(page, "obj.find", "find", "base");
    await card.filter({ hasText: "extra.ts · 1" }).waitFor();
    await attached.waitFor();
    await attachmentChanges(page, review, path, run);
    await earlyGo(page, attach);
    await staleActions(page, review, run, attach);
    await otherIndexes(page, review, run, attach);
  } finally {
    page.off("request", watch);
    run("detach", "HEAD");
    run("detach", "earlier");
    rmSync(path, { force: true });
    await page.unroute("**/owner/navigation", early);
  }
}

// A list from another comparison answers from that one's index. It stays, on
// whichever side the index is, while the reader's own lists follow its index.
async function otherIndexes(page, review, run, attach) {
  const press = (key) => page.keyboard.press(key);
  const panels = page.locator(".usagePanel");
  const attached = page.locator("footer").getByRole("button", { name: "Indexes · SCIP" });
  const read = async (ref) => {
    const at = page.getByRole("button", { name: "At", exact: true });
    await at.click();
    const search = page.getByLabel("Search branches, tags or commits");
    await search.fill(ref);
    await search.press("Enter");
    await at.filter({ hasText: ref }).waitFor();
    await point(page, "obj.find", "find");
    await attached.waitFor({ state: ref === "main" ? "visible" : "hidden" });
  };
  const uses = async () => {
    await point(page, "obj.find", "find");
    await press("w");
    await panels.last().locator(".results button").first().waitFor();
  };
  const recall = async () => {
    await page.locator(".commandsButton").click();
    await page.getByLabel("Find a command").fill("Recall last");
    await page.locator("dialog .option").first().waitFor();
    await press("Enter");
  };
  run("detach", "earlier");
  attach("HEAD", "more.ts");
  for (const [from, to] of [
    ["main", "earlier"],
    ["earlier", "main"],
  ]) {
    await page.goto(review.items[0].url);
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
    await read(from);
    await uses();
    const files = await panels.locator(".usageFile").allTextContents();
    await page.mouse.move(8, 8);
    await press("Escape");
    await panels.waitFor({ state: "hidden" });
    await read(to);
    await recall();
    await panels.locator(".locationHeader strong").hover();
    const again = [];
    const watch = (req) => {
      if (req.url().endsWith("/owner/navigation")) again.push(req.postDataJSON().action);
    };
    page.on("request", watch);
    const answered = page.waitForResponse(
      (res) =>
        res.url().endsWith("/owner/navigation") &&
        res.request().postDataJSON().action === "references",
    );
    await press("w");
    await (await answered).finished();
    await paint(page);
    page.off("request", watch);
    assert.deepEqual(again, ["references"], "the reader's index was read again");
    assert.equal(await panels.count(), 1);
    assert.deepEqual(await panels.locator(".usageFile").allTextContents(), files);
  }
  await uses();
  assert.equal(await panels.count(), 2);
  const changed = page.getByText("The index changed. Look up find again.", {
    exact: true,
  });
  // A row that is being checked goes with its list, and that is said.
  const checks = (req) =>
    req.url().endsWith("/owner/navigation") && req.postDataJSON().action === "references";
  const never = (route) => !checks(route.request()) && route.continue();
  await page.route("**/owner/navigation", never);
  const asked = page.waitForRequest(checks);
  // The one at the name. The other has no name on screen to point at.
  const own = page.locator('.usagePanel:not([data-arrow=""])');
  await own.locator(".results button").first().click();
  await asked;
  run("detach", "HEAD");
  await changed.waitFor();
  assert.equal(await panels.count(), 1);
  await page.unroute("**/owner/navigation", never);
  assert.equal(await page.locator('.code[aria-label="main.ts"]').count(), 1);

  // A recalled list follows the index of its own comparison, and the second pane
  // that it filled stays.
  attach("HEAD", "more.ts");
  await attached.waitFor();
  await page.getByRole("button", { name: "Close locations" }).first().click();
  await panels.waitFor({ state: "hidden" });
  await uses();
  await page.mouse.move(8, 8);
  await press("Escape");
  await read("earlier");
  await recall();
  await panels.locator(".results button").last().hover();
  await press("v");
  const second = page.locator(".secondPane");
  await second.filter({ hasText: "more.ts" }).waitFor();
  attach("earlier", "extra.ts");
  await attached.waitFor();
  await paint(page);
  assert.equal(await panels.count(), 1);
  assert.equal(await second.count(), 1);
  run("detach", "HEAD");
  await changed.waitFor();
  assert.equal(await panels.count(), 0);
  assert.equal(await second.count(), 1);
  await closeSecond(page);
  // Called back from history, its rows are still those of the old index.
  await press("Escape");
  await changed.waitFor({ state: "detached" });
  await recall();
  await changed.waitFor();
  assert.equal(await panels.count(), 0);
  run("detach", "earlier");
  attach("HEAD", "more.ts");
  await press("Escape");
  await parserFiles(page, { read, uses, recall, panels, changed });
  await keptRows(page, {
    read,
    uses,
    panels,
    detach: () => run("detach", "HEAD"),
  });
  // What follows starts from the submitted comparison.
  await page.mouse.move(8, 8);
  await press("Escape");
  await whole(page).click();
  await page.getByRole("button", { name: "At", exact: true }).filter({ hasText: "HEAD" }).waitFor();
  if (!(await page.locator(".code.split").count())) await press("s");
  await page.locator(".code.split .source").first().waitFor();
}

// Files that ran out of the parser's time are not an index of their own. A
// list stays when one is read after all, or runs out in a newer build.
async function parserFiles(page, { read, uses, recall, panels, changed }) {
  const navigation = "**/owner/navigation";
  for (const [then, now] of [
    ["without-0a1b", null],
    [null, "without-0a1b"],
  ]) {
    const asked = Promise.withResolvers();
    const answer = async (route) => {
      const { action, side } = route.request().postDataJSON();
      if (!["references", "attached", "attachments"].includes(action)) return route.continue();
      const response = await route.fetch();
      const body = await response.json();
      if (action === "references") body.attachment = then;
      else body[side] = now;
      await route.fulfill({ response, json: body });
      if (action !== "references") asked.resolve();
    };
    await read("earlier");
    await page.route(navigation, answer);
    await uses();
    await page.mouse.move(8, 8);
    await page.keyboard.press("Escape");
    await panels.waitFor({ state: "hidden" });
    await page.unroute(navigation, answer);
    await read("main");
    await page.route(navigation, answer);
    await recall();
    await asked.promise;
    await paint(page);
    assert.equal(await panels.count(), 1, `${then}, then ${now}`);
    assert.equal(await changed.count(), 0);
    await page.unroute(navigation, answer);
    await page.keyboard.press("Escape");
    await panels.waitFor({ state: "hidden" });
  }
}

// The rows of a list that such a change leaves open still open, and v
// still shows one, with and without an attached index.
async function keptRows(page, { read, uses, panels, detach }) {
  const navigation = "**/owner/navigation";
  const second = page.locator(".secondPane");
  const row = panels.locator(".results button").first();
  let left;
  const answer = async (route) => {
    const { action } = route.request().postDataJSON();
    const response = await route.fetch();
    const body = await response.json();
    const mark = (id) => [id, left].filter(Boolean).join(":") || null;
    if ("attachment" in body) body.attachment = mark(body.attachment);
    if (action === "attachments") for (const side in body) body[side] = mark(body[side]);
    await route.fulfill({ response, json: body });
  };
  const settled = settles(page, "/owner/navigation");
  // A page that is still reading links does not look for changes of them.
  const change = async (now) => {
    await settled();
    left = now;
    let told = false;
    const links = page
      .waitForResponse(
        (res) =>
          res.url().endsWith("/owner/navigation") &&
          res.request().postDataJSON().action === "links",
      )
      .finally(() => {
        told = true;
      });
    // A look that is under way when the window gets the focus is not repeated.
    const again = () =>
      page.evaluate(() => {
        window.dispatchEvent(new Event("focus"));
        return new Promise((done) => setTimeout(done, 300));
      });
    while (!told) await Promise.race([links, again()]);
    await links;
    await settled();
  };
  for (const attached of [true, false]) {
    if (!attached) detach();
    await read(attached ? "main" : "earlier");
    await page.route(navigation, answer);
    for (const now of ["without-0c2d", undefined]) {
      const which = `${attached ? "attached" : "parser"}, then ${now}`;
      // Only a page that has its links can notice a change of them.
      await point(page, "obj.find", "find");
      await page.locator(".signature").filter({ hasText: "more.ts" }).waitFor();
      await change("without-0a1b");
      await uses();
      await change(now);
      assert.equal(await panels.count(), 1, which);
      await row.hover();
      await page.keyboard.press("v");
      await second.waitFor().catch(() => assert.fail(`v did nothing: ${which}`));
      await change("without-0e3f");
      assert.equal(await second.count(), 1, `the pane closed: ${which}`);
      await row.click();
      await panels
        .locator('.results button[aria-current="true"]')
        .waitFor()
        .catch(() => assert.fail(`the row did not open: ${which}`));
      await closeSecond(page);
      await page.keyboard.press("Escape");
      // The row was in this file too. Its lines are there before Back has loaded, which
      // builds them again and closes the list that the next round has open by then.
      const pane = await page.locator("#source .block").elementHandle();
      await page.goBack();
      await pane.waitForElementState("hidden");
      await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
    }
    await page.unroute(navigation, answer);
    left = undefined;
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  }
}

// Model an input change with a detached fixture and hold the event so the
// command starts with the same cached links as a continuously focused window.
async function staleActions(page, review, run, attach) {
  const hold = await page.addInitScript(() => {
    const fetch = window.fetch;
    window.fetch = (url, init) =>
      url === "/owner/events" ? new Promise(() => {}) : fetch(url, init);
  });
  try {
    for (const action of ["g", "w", "row"]) {
      attach("HEAD", "more.ts");
      if (page.url() === review.items[0].url) await page.reload();
      else await page.goto(review.items[0].url);
      await point(page, "obj.find", "find");
      const card = page.locator(".signature");
      await card.filter({ hasText: "more.ts · 1" }).waitFor();
      const row = page.locator(".usagePanel button[data-index]").first();
      if (action === "row") {
        await page.keyboard.press("w");
        await row.waitFor();
      }
      run("detach", "HEAD");
      const refreshed = page.waitForResponse(
        (res) =>
          res.url().endsWith("/owner/navigation") &&
          res.request().postDataJSON().action === "links" &&
          res.request().postDataJSON().side === "head",
      );
      if (action === "row") await row.click();
      else await page.keyboard.press(action);
      if (action === "w" || action === "row")
        await page.locator(".usagePanel .provenance").getByText("Possible uses").waitFor();
      else await page.locator(".definitionPanel button.candidateRow").nth(1).waitFor();
      assert.equal(await page.locator('.code[aria-label="main.ts"]').count(), 1);
      assert.equal((await (await refreshed).json()).attachment, null);
      await page.keyboard.press("Escape");
      await page.mouse.move(0, 0);
    }
  } finally {
    await hold.dispose();
    await page.reload();
  }
}

// The real installer checks and unpacks both archive formats. Neither
// stand-in runs a toolchain or fetches any project dependencies.
async function indexReleases({ repo, put, cli }, downloads) {
  const archives = {};
  const server = createServer(async (req, res) => {
    res.end((await downloads.shift()) ?? archives[req.url]);
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  function pin(name, body, platforms) {
    archives[`/${name}`] = body;
    const digest = createHash("sha256").update(body).digest("hex");
    return {
      version: "1.2.3",
      url: `http://127.0.0.1:${server.address().port}/${name}`,
      sha256: Object.fromEntries(platforms.map((p) => [p, digest])),
    };
  }
  const tar = (path, contents) => {
    mkdirSync(join(repo, path, ".."), { recursive: true });
    put(path, contents);
    return execFileSync("tar", ["-czf", "-", path], { cwd: repo });
  };
  const rust = pin(
    "rust",
    gzipSync(`#!/bin/sh
case $(cat mode) in
  wait) echo 'rust-analyzer: reading crates' >&2; exec sleep 30 ;;
  fail) echo 'no default is configured' >&2; exit 1 ;;
esac
cp rust.scip "$4"
`),
    [
      "x86_64-unknown-linux-gnu",
      "aarch64-unknown-linux-gnu",
      "x86_64-apple-darwin",
      "aarch64-apple-darwin",
    ],
  );
  const python = {
    ...pin("python", tar("package/index.js", ""), ["any"]),
    packages: {},
    node: pin("node", tar("bin/node", '#!/bin/sh\ncp python.scip "$4"\n'), [
      "linux-x64",
      "linux-arm64",
      "darwin-x64",
      "darwin-arm64",
    ]),
  };
  try {
    cli(
      "config",
      "set",
      `index.rust=${JSON.stringify(rust)}`,
      `index.python=${JSON.stringify(python)}`,
    );
    return server;
  } catch (error) {
    server.close();
    throw error;
  }
}

// Two windows show one offer. An answer in one of them ends it in both, and the panel
// changes it.
async function indexOffer(page, near, cli, agent) {
  const project = (name) => {
    const repo = join(near, "..", name);
    mkdirSync(repo);
    writeFileSync(join(repo, "setup.py"), "");
    writeFileSync(join(repo, "order.py"), "def add(): pass\n");
    const names = file("order.py", occurrence(0, 4, 7, "local 1", true));
    writeFileSync(join(repo, "python.scip"), Buffer.from(names));
    writeFileSync(join(repo, ".gitignore"), "*.scip\n");
    execFileSync("git", ["init", "-q"], { cwd: repo });
    return repo;
  };
  const open = async (tab, repo) => {
    await tab.evaluate(
      async (path) => {
        const { owner } = await import("/session.js");
        const { exploration_id } = await (await owner("explore", { path })).json();
        location.hash = `explore=${exploration_id}`;
      },
      join(repo, "order.py"),
    );
    await tab.locator('.code[aria-label="order.py"]').waitFor();
  };
  const wish = (repo) => JSON.parse(cli("config", "get", "--repo", repo, "index.build"));
  const offer = (tab) => tab.locator(".messages > div").filter({ hasText: "precise index" });
  const popup = page.waitForEvent("popup");
  await page.evaluate(() => void window.open(location.href));
  const other = await popup;
  other.setDefaultTimeout(5000);
  try {
    cli("config", "unset", "index.build");
    const [yes, no] = ["offered", "refused"].map(project);
    await open(page, yes);
    await open(other, yes);
    await offer(page).getByText("runs the project's build scripts").waitFor();
    await offer(other).waitFor();
    // What the daemon said before it had the answer can come after it.
    let late = 0;
    const events = "**/owner/events";
    await page.route(events, async (route) => {
      const response = await route.fetch();
      const json = await response.json();
      if (json.build) json.build.offer = true;
      late += 1;
      await route.fulfill({ response, json }).catch(() => {});
    });
    await offer(page).getByRole("button", { name: "Build", exact: true }).click();
    await offer(other).waitFor({ state: "detached" });
    const before = late;
    await assertSoon(() => late > before + 1);
    assert.equal(await offer(page).count(), 0);
    await page.unroute(events);
    await page.getByRole("button", { name: "Indexes · SCIP" }).click();
    const keep = page.getByRole("checkbox", { name: "Build indexes here automatically" });
    assert.ok(await keep.isChecked());
    assert.equal(wish(yes).settings[0].value, "always");
    await keep.uncheck();
    await assertSoon(() => wish(yes).settings[0].value === "never");
    await page.keyboard.press("Escape");

    // A review does not follow the working tree, but shows the same code here.
    const items = [{ path: "order.py" }];
    const review = agent("submit", { repo: no, head: "WORKTREE", title: "Offer", items });
    await page.goto(review.items[0].url);
    await offer(page).waitFor();
    // The offer goes with its repository, also before the daemon knows of it. An answer
    // to it does nothing in another one.
    const last = page.waitForResponse(events);
    await page.route(events, () => {});
    // The daemon tells nothing from here on.
    await last;
    await open(page, yes);
    await offer(page).waitFor({ state: "detached" });
    const refused = await page.evaluate(async (repo) => {
      const { owner } = await import("/session.js");
      const exploration_id = /explore=(\w+)/.exec(location.hash)[1];
      return (await owner("build_index", { exploration_id, repo })).text();
    }, no);
    assert.match(refused, /another repository/);
    await page.unroute(events);

    await open(page, no);
    await offer(page).getByRole("button", { name: "No", exact: true }).click();
    await assertSoon(() => wish(no).settings[0].value === "never");
    await offer(page).waitFor({ state: "detached" });
    assert.equal(JSON.parse(cli("index", "list", "--repo", no)).builds.length, 0);
  } finally {
    await other.close();
    cli("config", "set", "index.build=never");
  }
}

async function assertSoon(holds) {
  for (const end = Date.now() + 5000; !holds(); await new Promise((r) => setTimeout(r, 50)))
    assert.ok(Date.now() < end, "It did not happen in 5 seconds");
}

export async function repositoryIndexes(page, fixture) {
  const { repo, put, commit, agent, cli } = fixture;
  const failed = Promise.withResolvers();
  const download = Promise.withResolvers();
  const removal = Promise.withResolvers();
  const server = await indexReleases(fixture, [failed.promise, download.promise]);
  const index = (...args) => JSON.parse(cli("index", ...args, "--repo", repo));
  const list = () => index("list").builds;
  const panel = page.getByRole("region", { name: "Repository indexes" });
  const rust = panel.getByRole("region", { name: "Rust" });
  const python = panel.getByRole("region", { name: "Python" });
  const button = (scope, name) => scope.getByRole("button", { name, exact: true });
  const source = (name) => button(page.locator("footer"), `Indexes · ${name}`);
  const press = (key) => page.keyboard.press(key);
  const show = (scope, text) => scope.getByText(text).first().waitFor();
  // Notices of the shared fixture's policy, and of settings that were just changed, can
  // cover panel buttons.
  const dismiss = page
    .locator(".messages > div")
    .filter({ hasText: /Policy warning|changed .+ → / })
    .getByRole("button", { name: "Dismiss" })
    .first();
  try {
    put(".gitignore", "Cargo.lock\nmode\n*.scip\n");
    put("Cargo.toml", "[package]\nname='fruit'\nversion='1.0.0'\n");
    put("pyproject.toml", "");
    put("Cargo.lock", "before");
    put("mode", "wait");
    put("order.py", "def add(): pass\n");
    mkdirSync(join(repo, "lib"));
    put("lib/setup.cfg", "");
    put("lib/util.py", "def add(): pass\n");
    put("lib/python.scip", Buffer.from(file("util.py", occurrence(0, 4, 7, "local 1", true))));
    put("order.rs", "fn add() {}\nfn total() { add() }\n");
    put("other.rs", `//${"x".repeat(2 ** 21)}`);
    const base = commit();
    put(
      "order.rs",
      "fn add() {}\nfn total() { add() }\nfn main() { total(); big(); pick(); tall(); raw() }\n",
    );
    put("other.rs", "fn pick() {}\n");
    put("tall.rs", `fn tall() {}${"\n".repeat(500_002)}`);
    put("raw.rs", "fn raw() {}\0");
    put("generated.rs", `fn big() {} fn pick() {} //${"x".repeat(2 ** 21)}`);
    commit();
    const def = occurrence(0, 3, 6, "local 1", true);
    const tall = "test cargo fruit 1.0 tall().";
    const big = "test cargo fruit 1.0 big().";
    const pick = "test cargo fruit 1.0 pick().";
    const raw = "test cargo fruit 1.0 raw().";
    put(
      "rust.scip",
      Buffer.from([
        ...file(
          "order.rs",
          def,
          occurrence(1, 13, 16, "local 1"),
          occurrence(2, 21, 24, big),
          occurrence(2, 28, 32, pick),
          occurrence(2, 36, 40, tall),
          occurrence(2, 44, 47, raw),
        ),
        ...file("generated.rs", occurrence(0, 3, 6, big, true), occurrence(0, 15, 19, pick, true)),
        ...file("other.rs", occurrence(0, 3, 7, pick, true)),
        ...file("tall.rs", occurrence(0, 3, 7, tall, true)),
        ...file("raw.rs", occurrence(0, 3, 6, raw, true)),
      ]),
    );
    put("python.scip", Buffer.from(file("order.py", occurrence(0, 4, 7, "local 1", true))));
    const review = agent("submit", {
      repo,
      base,
      head: "WORKTREE",
      title: "Order totals",
      mode: "non_blocking",
      items: [{ path: "order.rs" }, { path: "order.py" }],
    });
    await page.goto(review.items[0].url);
    await source("Parser").waitFor();
    assert.equal(await panel.count(), 0);
    await press("?");
    await show(page.locator("dialog"), "Repository indexes");
    assert.equal(
      await page
        .locator("dialog .option")
        .filter({ hasText: "Repository indexes" })
        .locator("kbd")
        .textContent(),
      "Shift-i",
    );
    // The arrow keys choose, and the words that Settings knows for a command find it.
    const option = page.locator("dialog .option");
    await page.keyboard.type("callers");
    await option.filter({ hasText: "Where used" }).waitFor();
    assert.equal(await option.count(), 1);
    await page.getByLabel("Find a command").fill("comment on");
    await option.nth(1).waitFor();
    await press("ArrowDown");
    assert.match(await page.locator("dialog .chosen").textContent(), /^Comment on file/);
    await press("Enter");
    await page.locator(".blurb textarea").waitFor();
    await press("Escape");
    await page.locator(".blurb textarea").waitFor({ state: "detached" });
    // A failed read can be retried without reopening the reader. A late notice
    // of a changed file reads again too, so none is answered before the retry.
    const reads = "**/owner/list_indexers";
    const retried = Promise.withResolvers();
    let refuse = true;
    await page.route(reads, async (route) => {
      if (refuse)
        return route.fulfill({
          status: 503,
          json: { error: { message: "Try again" } },
        });
      await retried.promise;
      return route.continue();
    });
    await routesApply(page);
    await press("Shift+i");
    await show(panel, "Try again");
    assert.equal(await panel.locator("button:focus").count(), 1);
    await page.addLocatorHandler(dismiss, (button) => button.click(), {
      noWaitAfter: true,
    });
    refuse = false;
    await button(panel, "Retry").click();
    retried.resolve();
    await show(rust, "rust-analyzer 1.2.3 · Not installed");
    assert.equal(await panel.getByRole("region", { name: "Go" }).count(), 0);
    await page.unroute(reads);
    assert.equal(await panel.locator('[role="alert"]').count(), 0);
    await show(panel, "precise definitions");
    assert.equal(await button(panel, "head").getAttribute("aria-pressed"), "true");
    await button(panel, "head").click();
    await show(rust, "No index");
    assert.equal(await panel.getByText(/run project code.*minutes/).count(), 1);
    await press("Shift+i");
    await panel.waitFor({ state: "hidden" });
    await source("Parser").click();
    const install = () => button(rust, "Install").click();
    const reopen = async () => {
      await press("Escape");
      await panel.waitFor({ state: "hidden" });
      await press("Shift+i");
      await show(rust, "rust-analyzer");
    };
    // Keep the download pending until the new panel has read the old state.
    await install();
    await show(panel, "Installing…");
    await reopen();
    failed.resolve("corrupt archive");
    await show(panel, "pinned checksum");
    await reopen();
    assert.equal(await panel.getByRole("alert").count(), 0);
    await install();
    await show(panel, "Installing…");
    await reopen();
    await reopen();
    await show(panel, "Installing…");
    assert.ok(await button(rust, "Install").isDisabled());
    assert.ok(await button(panel, "Build all projects").isDisabled());
    assert.ok(await button(python, "Build").isDisabled());
    assert.ok(await button(python, "Install").isDisabled());
    download.resolve();
    await show(rust, "1.2.3 · Installed");
    assert.equal(index("list").indexers.find((i) => i.language === "rust").installed, true);
    index("build", "--language", "rust");
    await show(rust, "rust-analyzer: reading crates");
    assert.ok(await button(rust, "Remove indexer").isDisabled());
    assert.ok(await button(python, "Build").isDisabled());
    assert.ok(await button(python, "Install").isDisabled());
    await press("j");
    await page.locator('.code[aria-label="order.py"] .source').first().waitFor();
    await press("k");
    await page.locator('.code[aria-label="order.rs"] .source').first().waitFor();
    await button(panel, "Cancel build").click();
    await show(rust, "cancelled");
    const colour = () =>
      rust.getByRole("status").evaluate((status) => getComputedStyle(status).color);
    const cancelled = await colour();
    assert.equal(list()[0].state, "cancelled");
    put("mode", "fail");
    await button(rust, "Build").click();
    await show(rust, "Missing a default Rust toolchain");
    assert.notEqual(await colour(), cancelled);
    assert.equal(list().length, 1);
    await show(rust, list()[0].error);
    put("mode", "ok");
    await button(rust, "Build").click();
    await show(rust, "Attached · current");
    await source("SCIP").waitFor();
    assert.equal(list().length, 1);
    await show(rust, "generated.rs:");
    assert.match(
      await rust.textContent(),
      /Files skipped · 1.*over the 2097152 that an index reads/,
    );
    await press("Escape");
    await point(page, "fn total", "add");
    await press("v");
    await show(page.locator(".secondPane"), "line 1");
    await press("q");
    await point(page, "fn main", "tall");
    await press("v");
    await show(page.locator(".secondPane"), "that this view shows");
    await press("q");
    await point(page, "fn main", "raw");
    await press("v");
    await show(page.locator(".secondPane"), "binary file");
    await press("q");
    await point(page, "fn main", "big");
    await show(page.locator(".signature"), "too large to index");
    await press("v");
    await show(page.locator(".secondPane"), "too large to index");
    await press("q");
    await point(page, "fn main", "pick");
    await press("g");
    await page
      .locator(".definitionPanel button.candidateRow")
      .filter({ hasText: "generated.rs" })
      .hover();
    await press("v");
    await show(page.locator(".secondPane"), "too large to index");
    await page
      .locator(".definitionPanel button.candidateRow")
      .filter({ hasText: "other.rs" })
      .hover();
    await press("v");
    await show(page.locator(".secondPane"), "that this view shows");
    await page.mouse.move(8, 8);
    await press("q");
    await press("q");
    await source("SCIP").click();
    const focus = () => page.evaluate(() => window.dispatchEvent(new Event("focus")));
    put("Cargo.lock", "after");
    // Let the parser finish before restoring the lockfile. A pending poll or
    // a CLI list of stale indexes would refresh links independently of focus.
    const stale = page.waitForResponse(async (response) => {
      if (!response.url().endsWith("/owner/navigation")) return false;
      const input = response.request().postDataJSON();
      if (input.action !== "links" || input.side !== "head") return false;
      // A refresh replaces the lookup before it.
      const batch = await liveBody(response);
      return batch && !batch.pending && !batch.attachment && batch.next === null;
    });
    await focus();
    await show(rust, "Attached · out of date");
    await stale;
    await paint(page);
    await source("Parser").waitFor();
    const requests = [];
    const record = (req) => {
      if (req.url().endsWith("/owner/navigation")) requests.push(req.postDataJSON().action);
    };
    page.on("request", record);
    const checked = page.waitForResponse(
      (res) =>
        res.url().endsWith("/owner/navigation") &&
        res.request().postDataJSON().action === "attachments",
    );
    await focus();
    await (await checked).finished();
    await paint(page);
    page.off("request", record);
    assert.deepEqual(requests, ["attachments"]);
    put("Cargo.lock", "before");
    await focus();
    await show(rust, "Attached · current");
    await source("SCIP").waitFor();
    // Exercise base first so the assertion cannot match a previous reuse.
    const reused = "Reused the current working-tree index";
    await button(panel, "base").click();
    await show(rust, "No index");
    assert.equal(await rust.getByText(reused).count(), 0);
    // A build covers the working tree, which would not help here.
    await show(panel, "differs from the working tree");
    assert.equal(await panel.getByRole("button", { name: /build/i }).count(), 0);
    await button(panel, "head").click();
    await show(rust, "Attached · current");
    await button(rust, "Rebuild").click();
    await show(rust, reused);
    put("Cargo.lock", "after");
    await focus();
    await show(rust, "Attached · out of date");
    assert.equal(await rust.getByText(reused).count(), 0);
    await show(rust, list()[0].error);
    await button(panel, "base").click();
    await show(rust, "No index");
    assert.equal(await rust.getByText(reused).count(), 0);
    await button(panel, "head").click();
    await button(rust, "Rebuild").click();
    await show(rust, "Attached · current");
    await source("SCIP").waitFor();
    assert.equal(await rust.getByText(reused).count(), 0);
    // The result outlives the panel that asked for it.
    await delayReply(
      page,
      "build_index",
      () => true,
      () => button(rust, "Rebuild").click(),
      reopen,
    );
    await show(rust, reused);
    put("mode", "wait");
    put("Cargo.lock", "again");
    await button(panel, "Build all projects").click();
    await show(python, "queued");
    await show(rust, "reading crates");
    // A detach can wait for another import. The build can be cancelled meanwhile.
    await delayReply(
      page,
      "detach_index",
      () => true,
      () => button(rust, "Detach").click(),
      async () => {
        await button(panel, "Cancel build").click();
        await show(python, "cancelled");
        assert.ok(await button(panel, "Build all projects").isDisabled());
      },
    );
    await show(rust, "No index");
    assert.equal(await rust.getByText(reused).count(), 0);
    await source("Parser").waitFor();
    put("mode", "ok");
    await button(panel, "Build all projects").click();
    await show(python, "Attached · current");
    await show(python, "No active Python virtual environment");
    await show(rust, "Attached · current");
    // A project below the root keeps an index beside the root's.
    const lib = python.getByRole("region", { name: "lib" });
    await show(lib, "Attached · current");
    assert.equal(list().length, 3);
    // Both lack the same environment.
    await show(python, "2 projects · No active Python");
    assert.equal(await python.getByText("No active Python").count(), 1);
    await button(rust, "Detach").click();
    await show(rust, "No index");
    await button(panel, "Build all projects").click();
    await show(python, reused);
    await show(rust, "Attached · current");
    assert.equal(await rust.getByText(reused).count(), 0);
    await show(lib, reused);
    await button(lib, "Detach").click();
    await show(lib, "No index");
    assert.ok(await button(python, "Rebuild").isEnabled());
    await show(python, "Attached · current");
    await press("Escape");

    // A page that follows the working tree, after an edit in another file. It looks
    // often enough to lose a look and still be in time.
    cli("config", "set", "viewer.refresh_ms=500");
    await page.evaluate(async (repo) => {
      const { owner } = await import("/session.js");
      const { exploration_id } = await (await owner("explore", { repo })).json();
      location.hash = `explore=${exploration_id}`;
    }, repo);
    // The review before has the same file, and a click there would stay in it. It names its
    // code "Saved working tree", and follows no edit.
    await button(page, "At")
      .filter({ hasText: /^Working tree/ })
      .waitFor();
    await page.locator('.file[data-path="order.rs"]').click();
    await source("SCIP").waitFor();
    const saved = readFileSync(join(repo, "order.py"));
    put("order.py", `${saved}# edited\n`);
    await source("Parser").waitFor();
    await press("Shift+i");
    await rust.getByTitle("Built for an earlier state").waitFor();
    put("mode", "wait");
    await button(rust, "Rebuild").click();
    await show(rust, "reading crates");
    await press("Escape");
    const building = page.locator("footer").getByText("Building index…");
    await building.waitFor();
    // In a narrow window the buttons still fit in one row beside it.
    const rows = await page.locator("footer").evaluate((footer) => {
      const others = [...footer.children].filter((el) => !el.matches("span") && el.offsetWidth);
      const status = getComputedStyle(footer.querySelector(".cut"));
      const widths = others.map((el) => el.getBoundingClientRect().width);
      const room = parseFloat(status.paddingLeft) + parseFloat(status.paddingRight) + 1;
      footer.style.width = `${widths.reduce((a, b) => a + b, room)}px`;
      const tops = new Set(others.map((el) => el.offsetTop));
      footer.style.width = "";
      return tops.size;
    });
    assert.equal(rows, 1);
    // Another run of the daemon, and what it says of builds.
    const messages = page.locator(".messages");
    let said = { running: false };
    const events = "**/owner/events";
    await page.route(events, async (route) => {
      // The daemon does not hold the answer for a tab that nobody sees.
      const postData = { ...route.request().postDataJSON(), unseen: true };
      const response = await route.fetch({ postData });
      const json = await response.json();
      if (json.build) {
        json.run = 1;
        Object.assign(json.build, said);
      }
      // One can be under way when the route goes.
      await route.fulfill({ response, json }).catch(() => {});
    });
    const cut = messages.getByText("The index build ended when Review Master restarted.");
    await cut.waitFor();
    assert.equal(await building.count(), 0);
    await press("Escape");
    await cut.waitFor({ state: "detached" });
    said = { running: false, gave_up: true };
    const old = messages.getByText("The index stays out of date for now.");
    await old.waitFor();
    said = { running: false };
    await old.waitFor({ state: "detached" });
    await page.unroute(events);
    await building.waitFor();
    index("cancel");
    await building.waitFor({ state: "detached" });
    put("mode", "fail");
    index("build", "--language", "rust");
    await show(page.locator(".messages"), "An index build failed.");
    await button(page.locator(".messages"), "Show why").click();
    await show(rust, "Missing a default Rust toolchain");
    await press("Escape");
    put("mode", "ok");
    index("build", "--language", "rust");
    await show(page.locator(".messages"), "The index is ready.");
    await source("SCIP").waitFor();
    put("order.py", saved);
    await page.goto(review.items[0].url);
    await source("SCIP").click();

    await page.route(
      "**/owner/remove_indexer",
      async (route) => {
        await removal.promise;
        await route.continue();
      },
      { times: 1 },
    );
    await button(rust, "Remove indexer").click();
    await show(panel, "Working…");
    await reopen();
    await show(rust, "1.2.3 · Installed");
    await show(panel, "Working…");
    assert.ok(await button(rust, "Detach").isDisabled());
    removal.resolve();
    await show(rust, "Not installed");
    await show(rust, "Attached · current");
    // The same language on two snapshots. Only the selected side changes.
    put("base.scip", Buffer.from(file("order.rs", def)));
    index("attach", base, join(repo, "base.scip"), "--language", "rust");
    await button(panel, "base").click();
    await show(python, "No index");
    await show(panel, `Commit ${base.slice(0, 9)} · tree `);
    await show(rust, "Attached · current");
    await button(rust, "Detach").click();
    await show(rust, "No index");
    await button(panel, "head").click();
    await show(rust, "Attached · current");
    put("order.rs", "// checkout moved\n");
    await button(rust, "Detach").click();
    // The one of the edited state is left.
    await rust.getByTitle("Built for an earlier state").waitFor();
    await show(python, "Attached · current");
    await source("Parser").waitFor();
    await press("Escape");
    await indexOffer(page, repo, cli, agent);
  } finally {
    failed.resolve();
    download.resolve();
    removal.resolve();
    server.close();
    await page.removeLocatorHandler(dismiss);
    cli("config", "unset", "viewer.refresh_ms");
    cli("config", "unset", "index.rust");
    cli("config", "unset", "index.python");
  }
}
