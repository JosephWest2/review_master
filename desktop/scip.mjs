import assert from "node:assert/strict";
import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { stallFileLinks } from "./documentation.mjs";
import { atTheName, moveToName, point, rowKeys } from "./navigation.mjs";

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
const symbol = (id, name, form, help) => [
  ...field(1, id),
  ...field(6, name),
  ...field(7, field(5, form)),
  ...field(3, help),
];

function index(destination) {
  const id = "test npm example 1.0 find().";
  const remote = "test npm external 2.1 remote().";
  return Buffer.from([
    ...field(1, field(2, field(1, "example"))),
    ...file("main.ts", occurrence(5, 6, 10, id), occurrence(7, 0, 6, remote)),
    ...file(
      destination,
      occurrence(0, 16, 20, id, true),
      field(3, symbol(id, "find", "find(): Item", "Finds the **current** item.")),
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
    await (await arrived).finished();
    await paint(page);
  } finally {
    release.resolve();
    await page.unroute(pattern, hold);
  }
}

async function changeDuringLookup(page, attach) {
  // Deliver the old lookup only after the reader has received the new
  // attachment. Where used should retry, and Peek must drop its old rows.
  for (const [key, current, next] of [
    ["w", "more.ts", "extra.ts"],
    ["v", "extra.ts", "more.ts"],
  ]) {
    await point(page, "obj.find", "find");
    await page
      .locator(".signature")
      .filter({ hasText: `${current} · 1` })
      .waitFor();
    await delayReply(
      page,
      key === "w" ? "navigation" : "file_rows",
      (input) => (key === "w" ? input.action === "references" : input.limit === 18),
      () => page.keyboard.press(key),
      async () => {
        const updated = page.waitForResponse(
          async (res) =>
            res.url().endsWith("/owner/navigation") &&
            res.request().postDataJSON().side === "head" &&
            (await res.json()).links?.some((l) => l.answer.target?.path === next),
        );
        attach("HEAD", next);
        await updated;
        await paint(page);
      },
    );
    if (key === "w") {
      await page.locator(".usageFile").filter({ hasText: next }).waitFor();
      await page.keyboard.press("Escape");
    } else assert.equal(await page.locator(".peek").count(), 0);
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
    assert.equal(await panel.locator(".locationCount").textContent(), "64");
    run("detach", "HEAD");
    release.resolve();
    await panel.waitFor({ state: "hidden" });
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
  for (const change of ["none", "replace", "detach"]) {
    await point(page, "math.compute", "compute");
    await page.locator(".signature .provenance").getByText("Definition", { exact: true }).waitFor();
    const showUses = async () => {
      await page.keyboard.press("w");
      await more.waitFor();
      assert.equal(await count.textContent(), "64");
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
    await page.getByRole("combobox", { name: "Earlier lists" }).selectOption("0");
    if (change === "none") {
      await panel.getByText("69", { exact: true }).waitFor();
    } else {
      await more.click();
      await panel.getByText("Index changed. Run Where used again.").waitFor();
      assert.equal(await count.textContent(), "64");
      assert.equal(await more.count(), 0);
    }
    await page.keyboard.press("Escape");
  }
  await partialUses(page, path, run);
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
  for (const file of ["lib.ts", "main.ts"])
    assert.doesNotMatch(await rows(file).first().textContent(), /Possible uses/);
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
    await page.locator(".peek").filter({ hasText: "extra.ts" }).waitFor();
    await page.keyboard.press("Escape");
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
    assert.equal(result.occurrences, 3);
    assert.equal(result.documents, 2);
    assert.equal(result.tool, "example");
  };
  const card = page.locator(".signature");
  const attached = page.locator("footer").filter({ hasText: /\bSCIP\b/ });
  const press = (key) => page.keyboard.press(key);
  const requests = [];
  const watch = (req) => {
    if (req.url().endsWith("/owner/navigation")) requests.push(req.postDataJSON().action);
  };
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
    assert.match(await card.textContent(), /find\(\): Item/);
    assert.equal(await card.locator("strong").filter({ hasText: "current" }).count(), 1);
    await attached.waitFor();
    assert.equal(await card.locator(".provenance").textContent(), "Definition");
    assert.doesNotMatch(await card.textContent(), /\bSCIP\b/);
    assert.equal(await top(), before);
    // Change only the second slot. The existing hover must track both IDs.
    writeFileSync(
      path,
      Buffer.from(file("extra.ts", occurrence(0, 16, 20, "test npm example 1.0 find().", true))),
    );
    run("attach", "HEAD", path, "--language", "go");
    rmSync(path);
    await card.locator(".candidateRow").nth(1).waitFor();
    assert.equal(await card.locator(".candidateRow").count(), 2);
    run("detach", "HEAD", "--language", "go");
    await card.locator(".candidateRow").first().waitFor({ state: "hidden" });
    await card.filter({ hasText: "more.ts · 1" }).waitFor();
    await point(page, "obj.find", "find", "base");
    await card.locator(".candidateRow").first().waitFor();
    await attached.waitFor({ state: "hidden" });
    assert.equal(await card.locator(".candidateRow").count(), 2);
    attach("earlier", "extra.ts");
    await card.filter({ hasText: "extra.ts · 1" }).waitFor();
    await attached.waitFor();
    await press("v");
    await page
      .locator(".peek")
      .filter({ hasText: "base · line 1" })
      .filter({ hasText: "extra.ts" })
      .waitFor();
    assert.doesNotMatch(await page.locator(".peek").textContent(), /\bSCIP\b/);
    await press("Escape");
    await page.locator(".peek").waitFor({ state: "hidden" });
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
    assert.match(await panel.locator(".usageDeclaration").textContent(), /find\(\): Item/);
    assert.equal(await panel.locator(".locationHeader .provenance").count(), 0);
    assert.doesNotMatch(await panel.textContent(), /\bSCIP\b/);
    await attached.waitFor();
    const uses = await results.locator("button").allTextContents();
    assert.equal(uses.length, 2);
    assert.match(uses[0], /Definition/);
    assert.match(uses[0], /export function find\(\)/);
    assert.match(uses[1], /obj\.find\(\)/);
    assert.deepEqual(await results.locator(".usageFile").allTextContents(), ["more.ts", "main.ts"]);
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
    await page.locator('.code[aria-label="more.ts"] .row.active').waitFor();
    assert.match(await page.locator(".banner").textContent(), /^Where used · head · line 1\b/);
    await page.goBack();
    await page.locator('.code[aria-label="main.ts"] .row.active').waitFor();
    await page.getByRole("button", { name: "Close locations" }).click();
    // Index answers open in the same pop-up as the parser's.
    await point(page, "obj.find", "find");
    await card.filter({ hasText: "more.ts · 1" }).waitFor();
    await press("w");
    await results.locator("button").nth(1).waitFor();
    await atTheName(page, panel);
    await rowKeys(
      page,
      results.locator("button").first(),
      /more\.ts/,
      page.locator('.code[aria-label="more.ts"] .row.active'),
    );
    await page.goBack();
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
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
  } finally {
    page.off("request", watch);
    run("detach", "HEAD");
    run("detach", "earlier");
    rmSync(path, { force: true });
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
    for (const action of ["g", "click", "w", "row", "peek"]) {
      attach("HEAD", "more.ts");
      if (page.url() === review.items[0].url) await page.reload();
      else await page.goto(review.items[0].url);
      const pos = await point(page, "obj.find", "find");
      const card = page.locator(".signature");
      await card.filter({ hasText: "more.ts · 1" }).waitFor();
      const row = page.locator(".usagePanel button[data-index]").first();
      const open = page.getByRole("button", { name: "Open definition", exact: true });
      if (action === "row") {
        await page.keyboard.press("w");
        await row.waitFor();
      }
      if (action === "peek") {
        await page.keyboard.press("v");
        await open.waitFor();
      }
      run("detach", "HEAD");
      const refreshed = page.waitForResponse(
        (res) =>
          res.url().endsWith("/owner/navigation") &&
          res.request().postDataJSON().action === "links" &&
          res.request().postDataJSON().side === "head",
      );
      if (action === "click") await page.mouse.click(...pos);
      else if (action === "row") await row.click();
      else if (action === "peek") await open.click();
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
