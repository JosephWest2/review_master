import assert from "node:assert/strict";
import { mkdirSync, renameSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { change } from "./installation.mjs";

const chart = [
  "flowchart LR",
  "  accTitle: Review process",
  "  A[Draft] --> B[Ready]",
  '  click B "https://example.invalid/"',
  "",
].join("\n");
const journeys = [
  {
    source: [
      "journey",
      "    title My working day",
      "    section Go to work",
      "      Make tea: 5: Me",
      "      Go upstairs: 3: Me",
      "",
    ].join("\n"),
    labels: ["My working day", "Go to work", "Make tea", "Go upstairs", "Me"],
  },
  {
    source: [
      "journey",
      "  title A long day preparing release notes and checking the final build before publication",
      "  section Check the first release candidate with the whole team",
      "    Review changes since the previous release: 4: Release coordinator, Me",
      "  section Publish",
      "    Send the announcement to everyone: 5: Me",
      "",
    ].join("\n"),
    labels: [
      "A long day preparing release notes and checking the final build before publication",
      "Check the first release candidate with the whole team",
      "Review changes since the previous release",
      "Publish",
      "Send the announcement to everyone",
      "Release coordinator",
      "Me",
    ],
  },
];
const invalid = [
  "journey\n  section Broken\n    Missing score\n",
  "journey\n  section Broken\n    Bad score: nope: Me\n",
];

// Inspect the test fixture in the sandbox at rasterization time. Record the
// actual text bounds so a matching title or a nonempty canvas alone can't pass.
function traceJourneys() {
  if (location.pathname !== "/diagram.html") return;
  window.journeys = [];
  const serialize = XMLSerializer.prototype.serializeToString;
  XMLSerializer.prototype.serializeToString = function (svg) {
    const result = serialize.call(this, svg);
    if (svg.getAttribute?.("aria-roledescription") === "journey") {
      const copy = document.body.appendChild(document.importNode(svg, true));
      const bounds = copy.getBoundingClientRect();
      window.journeys.push(
        Array.from(copy.querySelectorAll("text"), (text) => {
          const box = text.getBoundingClientRect();
          const rect = text.parentElement.querySelector(":scope > rect")?.getBoundingClientRect();
          return {
            label: text.textContent,
            x: box.x - bounds.x,
            y: box.y - bounds.y,
            width: box.width,
            height: box.height,
            fits: !rect || (box.left >= rect.left && box.right <= rect.right),
          };
        }),
      );
      copy.remove();
    }
    return result;
  };
}

async function checkJourneys(page, doc) {
  for (const [i, { source, labels }] of journeys.entries()) {
    const heading = doc.getByRole("heading", { name: `Journey ${i}` });
    await heading.scrollIntoViewIfNeeded();
    const figure = doc
      .locator("figure")
      .filter({ has: page.locator("pre").filter({ hasText: source.trim() }) });
    const canvas = figure.locator("canvas");
    await canvas.waitFor();
    const frame = page.frames().find((f) => f.url().endsWith("/diagram.html"));
    const boxes = await frame.evaluate(
      (title) => window.journeys.find((drawing) => drawing.some((box) => box.label === title)),
      labels[0],
    );
    assert.deepEqual(boxes.map((box) => box.label).sort(), [...labels].sort());
    assert.ok(
      await canvas.evaluate((image, boxes) => {
        const c = document.createElement("canvas");
        c.width = image.width;
        c.height = image.height;
        const ctx = c.getContext("2d");
        ctx.drawImage(image, 0, 0);
        return boxes.every(({ x, y, width, height, fits }) => {
          if (!fits || x < 0 || y < 0 || x + width > c.width || y + height > c.height) return false;
          const pixels = ctx.getImageData(x, y, width, height).data;
          for (let j = 0; j < pixels.length; j += 4) {
            if (
              pixels[j] > 180 &&
              pixels[j + 1] > 180 &&
              pixels[j + 2] > 180 &&
              pixels[j + 3] > 180
            )
              return true;
          }
          return false;
        });
      }, boxes),
      "every journey label has visible ink inside the drawing",
    );
    await figure.locator("summary").click();
    assert.equal(await figure.locator("pre").textContent(), source);
    await figure.locator("summary").click();
  }
  await doc.getByText("After journey").scrollIntoViewIfNeeded();
  await doc.getByRole("img", { name: "Still working" }).waitFor();
  for (const source of invalid) {
    const fallback = doc.locator("article > pre").filter({ hasText: source.trim() });
    assert.equal(await fallback.textContent(), source);
  }
  // Drawing a diagram can move the ones above it between the press and the
  // release of a click. The last diagram is drawn, so nothing moves now.
  const figure = doc
    .locator("figure")
    .filter({ has: page.locator("pre").filter({ hasText: journeys[1].source.trim() }) });
  const view = figure.locator(".diagram-view");
  await view.evaluate((el) => {
    el.style.width = "320px";
  });
  await figure.getByText("Fit width").click();
  assert.ok(await view.evaluate((el) => el.scrollWidth <= el.clientWidth + 1));
  await figure.getByText("Enlarge").click();
  assert.ok(await view.evaluate((el) => el.scrollWidth > el.clientWidth));
}

const file = [
  "# How it works",
  "",
  "~~~MeRmAiD",
  chart.trimEnd(),
  "~~~",
  "",
  "~~~mermaid",
  "flowchart LR",
  "A -->",
  "~~~",
  "",
  "> ~~~mermaid",
  "> sequenceDiagram",
  "> A->>B: Ready?",
  "> ~~~",
  "",
  "~~~ts",
  "const answer = 42;",
  "~~~",
  ...journeys.map(({ source }, i) => `\n## Journey ${i}\n\n~~~mermaid\n${source}~~~\n`),
  ...invalid.map((source) => `~~~mermaid\n${source}~~~\n`),
  "## After journey",
  "~~~mermaid",
  "flowchart LR",
  "accTitle: Still working",
  "C --> D",
  "~~~",
].join("\n");

// A diagram higher and wider than the window, between two texts.
const text = (name) =>
  Array.from({ length: 8 }, (_, i) => `## ${name} ${i}\n\n${"Words. ".repeat(60)}`).join("\n\n");
const tall = [
  text("Before"),
  "~~~mermaid\nflowchart TD",
  ...Array.from({ length: 14 }, (_, i) => `A0 --> B${i}[A step to the side ${i}]`),
  ...Array.from({ length: 11 }, (_, i) => `A${i} --> A${i + 1}`),
  "~~~\n",
  // Its source is higher than the drawing.
  "~~~mermaid\nflowchart LR",
  ...Array.from({ length: 20 }, () => "%% A comment"),
  "C --> D\n~~~\n",
  text("After"),
].join("\n");

// A return to a place inside a diagram, before and after it is drawn again.
async function keepsPlace(page, url, window) {
  await page.goto(url);
  const doc = page.locator(".document");
  await doc.locator("h2").first().waitFor();
  const source = doc.locator("pre").filter({ hasText: "flowchart TD" });
  // Either of the two can be drawn first.
  const figure = doc
    .locator(".md-diagram")
    .filter({ has: page.locator("pre").filter({ hasText: "flowchart TD" }) });
  await source.scrollIntoViewIfNeeded();
  await figure.locator("canvas").waitFor({ timeout: 11_000 });
  await figure.getByText("Fit width").click();
  await figure.locator("summary").click();
  const spot = () =>
    figure.evaluate((el) => {
      const top = el.closest(".document").getBoundingClientRect().top;
      const flat = el.nextElementSibling;
      return [el, flat, flat.nextElementSibling].map((n) => n.getBoundingClientRect().top - top);
    });
  const settled = () =>
    page.evaluate(async () => {
      for (let i = 0; i < 6; i++) await new Promise(requestAnimationFrame);
    });
  const inside = () =>
    figure.evaluate((el) => {
      const doc = el.closest(".document");
      doc.scrollTop += el.getBoundingClientRect().top - doc.getBoundingClientRect().top + 250;
    });
  await inside();
  await doc.locator(".md-diagram canvas").nth(1).waitFor();
  await settled();
  const before = await spot();
  const same = async (when) => {
    const now = await spot();
    for (const [i, y] of before.entries())
      assert.ok(Math.abs(now[i] - y) <= 1, `${when}: from ${before} to ${now}`);
  };
  const drawing = Promise.withResolvers();
  await page.route("**/diagram.html", async (route) => {
    await drawing.promise;
    await route.continue();
  });
  // Left again before it is drawn, it keeps what the reader chose.
  for (let i = 0; i < 2; i++) {
    await page.reload();
    await source.waitFor();
    await settled();
    await same("before the drawing");
  }
  // Meanwhile its source is in view.
  assert.ok(
    await source.evaluate((el) => {
      const { top } = el.closest(".document").getBoundingClientRect();
      return el.getBoundingClientRect().top >= top - 1;
    }),
  );
  drawing.resolve();
  await figure.locator("canvas").waitFor({ timeout: 11_000 });
  await settled();
  await same("after the drawing");
  await figure.getByText("Enlarge").waitFor();
  await page.unroute("**/diagram.html");
  // Back in a narrower window, the room is as high as the drawing will be there.
  const height = () => figure.evaluate((el) => el.getBoundingClientRect().height);
  const size = await window.evaluate((w) => w.getContentSize());
  const resize = async (width) => {
    await window.evaluate((w, size) => w.setContentSize(...size), [width, size[1]]);
    await page.waitForFunction((width) => innerWidth === width, width);
    await settled();
  };
  // Both without the file panel. Where it goes, the document gets wider.
  await resize(860);
  await page.locator("aside").waitFor({ state: "hidden" });
  const wide = await height();
  await page.goto(new URL("/", url).href);
  await page.locator(".launcher").waitFor();
  await resize(560);
  const narrow = Promise.withResolvers();
  await page.route("**/diagram.html", async (route) => {
    await narrow.promise;
    await route.continue();
  });
  await page.goBack();
  await source.waitFor();
  await settled();
  const room = await height();
  assert.ok(room < wide - 50, `the room is still ${room} high, after ${wide}`);
  narrow.resolve();
  await figure.locator("canvas").waitFor({ timeout: 11_000 });
  await settled();
  const drawn = await height();
  assert.ok(Math.abs(drawn - room) <= 1, `a room of ${room} for a drawing of ${drawn}`);
  await page.unroute("**/diagram.html");
  await resize(size[0]);
  // Its room goes with what was in it. Sideways it stays as well.
  await figure.locator("summary").click();
  await settled();
  assert.ok((await spot())[1] < before[1] - 50);
  await figure.getByText("Enlarge").click();
  const view = figure.locator(".diagram-view");
  await view.evaluate((el) => {
    el.scrollLeft = 90;
  });
  await page.reload();
  await figure.locator("canvas").waitFor({ timeout: 11_000 });
  assert.equal(await view.evaluate((el) => el.scrollLeft), 90);
  // Once it is known that nothing will be drawn, the room goes and the source
  // stays where the reader sees it. The old height is not kept.
  // One that had a room is in an element of its own.
  const plain = doc.locator("article > pre, article > :not(.md-diagram) > pre");
  const alone = () =>
    source.evaluate((el) => {
      const { top } = el.closest(".document").getBoundingClientRect();
      const block = el.closest("article > *");
      const after = block.nextElementSibling.getBoundingClientRect().top;
      const box = el.getBoundingClientRect();
      return [box.top - top, after - box.bottom, box.bottom - top];
    });
  // With `waits`, the other diagram has no answer until `answer` is called.
  const drawsNothing = (waits) =>
    page.route("**/diagram.html", (route) =>
      route.fulfill({
        contentType: "text/html",
        body: `<script>onmessage = (e) => {
          const none = () => e.ports[0].postMessage(null);
          if (${waits} && e.data.source.includes("%% A comment")) window.answer = none;
          else none();
        }</script>`,
      }),
    );
  async function undrawn() {
    await drawsNothing(false);
    await page.reload();
    await plain.filter({ hasText: "flowchart TD" }).waitFor({ timeout: 11_000 });
    await settled();
    return alone();
  }
  // Higher than what is in view of its room, it ends where the room did.
  const end = await figure.evaluate((el) => {
    const doc = el.closest(".document");
    const { top, height } = doc.getBoundingClientRect();
    doc.scrollTop += el.getBoundingClientRect().bottom - top - 0.6 * height;
    return el.getBoundingClientRect().bottom - top;
  });
  await settled();
  const [start, , bottom] = await undrawn();
  assert.ok(start < 0, `the source starts in view, at ${start}`);
  assert.ok(Math.abs(bottom - end) <= 4, `source ends at ${bottom}, not ${end}`);
  // The source of the other one scrolls in its room, and keeps the focus and
  // what is selected. In a high window either of the two can be tried first.
  const second = doc.locator("pre").filter({ hasText: "%% A comment" });
  const kept = () =>
    second.evaluate((el) => [document.activeElement === el, `${getSelection()}`.length > 200]);
  await page.unroute("**/diagram.html");
  await second.scrollIntoViewIfNeeded();
  await page.reload();
  await doc
    .locator(".md-diagram")
    .filter({ has: page.locator("pre").filter({ hasText: "%% A comment" }) })
    .locator("canvas")
    .waitFor({ timeout: 11_000 });
  await drawsNothing(true);
  await page.reload();
  const holder = page.locator(".diagram-frame");
  await holder.waitFor({ state: "attached" });
  const frame = await (await holder.elementHandle()).contentFrame();
  await second.scrollIntoViewIfNeeded();
  await frame.waitForFunction(() => window.answer);
  await second.evaluate((el) => {
    el.focus({ preventScroll: true });
    getSelection().selectAllChildren(el);
  });
  assert.deepEqual(await kept(), [true, true]);
  await frame.evaluate(() => window.answer());
  await plain.filter({ hasText: "%% A comment" }).waitFor({ timeout: 11_000 });
  await settled();
  assert.deepEqual(await kept(), [true, true]);
  // Lower than that, it is at the top edge and stays there.
  await page.unroute("**/diagram.html");
  await page.reload();
  await source.scrollIntoViewIfNeeded();
  await figure.locator("canvas").waitFor({ timeout: 11_000 });
  await inside();
  const [edge, gap] = await undrawn();
  assert.ok(edge > -1 && edge < 100 && gap < 50, `source at ${edge}, with ${gap} below`);
  // A low window does not show the other room yet, and it is tried in view only.
  await second.scrollIntoViewIfNeeded();
  await plain.nth(1).waitFor({ timeout: 11_000 });
  await settled();
  const left = await alone();
  await page.unroute("**/diagram.html");
  await page.route("**/diagram.html", () => {});
  await page.reload();
  await source.waitFor();
  await settled();
  assert.equal(await figure.count(), 0);
  const again = await alone();
  for (const [i, y] of left.entries())
    assert.ok(Math.abs(again[i] - y) <= 1, `without a room: from ${left} to ${again}`);
  await page.unroute("**/diagram.html");
  // Find goes to the source of the diagram that fills the pane, with the pointer
  // in the margin.
  await page.reload();
  await figure.locator("canvas").waitFor({ timeout: 11_000 });
  const line = await figure.evaluate((el) => {
    const doc = el.closest(".document");
    const { top, height } = doc.getBoundingClientRect();
    doc.scrollTop += el.getBoundingClientRect().bottom - top - 0.8 * height;
    return parseInt(el.dataset.lines, 10);
  });
  const pane = await doc.boundingBox();
  await page.mouse.move(pane.x + 9, pane.y + 90);
  await page.mouse.move(pane.x + 4, pane.y + 99);
  await page.keyboard.press("Control+f");
  await page.locator(".code .source").first().waitFor();
  await page.locator(".findBar input").first().waitFor();
  await settled();
  const first = await page.locator(".code .row").evaluateAll((rows) => {
    const edge = rows[0].closest(".code").getBoundingClientRect().top;
    return +rows.find((row) => row.getBoundingClientRect().bottom > edge + 2).dataset.row + 1;
  });
  assert.ok(Math.abs(first - line) <= 1, `line ${first} on top, and not ${line}`);
  await page.keyboard.press("Escape");
  await doc.waitFor();
}

// Capture fixed milestones from the sandbox while testing. The source can
// contain private text, including in parser errors, so do not log messages.
function traceDiagram() {
  if (location.pathname !== "/diagram.html") return;
  // Emit only fixed milestones while the frame is alive. Its timeout
  // removes the whole document, including its performance entries.
  const mark = (name) => console.debug(`diagram:${name}`);
  mark("frame");
  document.addEventListener("DOMContentLoaded", () => mark("parsed"));
  window.addEventListener("error", () => mark("error"));
  document.addEventListener("securitypolicyviolation", () => mark("policy"));
  window.addEventListener("load", () => mark(window.mermaid ? "loaded" : "no-library"));
  window.addEventListener("message", () => mark("requested"));
  const decode = HTMLImageElement.prototype.decode;
  HTMLImageElement.prototype.decode = function () {
    mark("decode");
    return decode.call(this);
  };
  const bitmap = window.createImageBitmap;
  window.createImageBitmap = function (...args) {
    mark("bitmap");
    return bitmap.apply(this, args);
  };
  const send = MessagePort.prototype.postMessage;
  MessagePort.prototype.postMessage = function (...args) {
    mark(args[0]?.bitmap instanceof ImageBitmap ? "drawing" : "fallback");
    return send.apply(this, args);
  };
}

const guide = [
  "# The guide",
  "Read [the next page](two.md), [its end](two.md#the-end), [a line](../lines.txt#L30),",
  "[a lost page](lost.md), [a secret](../../secret.md) or [the web](https://example.invalid/).",
  "A claim[^why].",
  "",
  "[^why]: The reason.",
  "",
  "~~~mermaid",
  "flowchart LR",
  "  accTitle: Bright",
  "  A[Ready]:::bright -->|goes| B[Done]",
  "  classDef bright fill:yellow",
  "~~~",
  // Nothing here is as dark as a label that fits what is under it.
  "~~~mermaid",
  "flowchart LR",
  "  accTitle: Unfilled",
  '  subgraph S [" "]',
  "    A[Without a fill]",
  "  end",
  "  style S fill:#fff3c4",
  "  style A fill:none",
  "~~~",
  "~~~mermaid",
  "sequenceDiagram",
  "  accTitle: Region",
  "  participant A",
  "  rect rgb(255, 250, 205)",
  "    A->>A: Over a light region",
  "  end",
  "~~~",
  "~~~mermaid",
  "sequenceDiagram",
  "  accTitle: Numbered",
  "  autonumber",
  "  A->>B: Ask",
  "~~~",
  "",
  `|Name|Path|Text|\n|---|---|---|\n|One<br>two|\`${"a_long_name/".repeat(8)}\`|${"Words. ".repeat(30)}|`,
  "",
  "Also \u202e[https://example.com/](https://пример.invalid/a?b#c), <https://example.invalid/>,",
  "[\u202ea name](https://example.com@example.invalid/), [a mail](mailto:a@example.invalid)",
  "and ![a picture](https://example.invalid/a.png).",
  "",
  "Words.\n\n".repeat(80),
].join("\n");
const next = `# Two\n\n${"Words.\n\n".repeat(80)}## The end\n\nBack to [the top](#).\n`;

// The address on screen is the one that opens, in a tab of its own and after a press only.
async function opensWeb(page, doc) {
  const web = await doc
    .locator("a")
    .evaluateAll((links) => links.map((a) => [a.textContent, a.href, a.title]));
  const site = "https://example.invalid/";
  const other = "https://xn--e1afmkfd.invalid/a?b#c";
  assert.deepEqual(web, [
    [`the web (${site})`, site, site],
    [`https://example.com/ (${other})`, other, other],
    [site, site, site],
  ]);
  // Characters that turn text around do not reach an address: it starts at its left end.
  const starts = await doc.locator("p", { hasText: "Also" }).evaluate((p) =>
    [...p.querySelectorAll("a, bdi")].map((el) => {
      const text = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      const range = document.createRange();
      const node = text.nextNode();
      const left = (i) => {
        range.setStart(node, i);
        range.setEnd(node, i + 1);
        return range.getBoundingClientRect().left;
      };
      return left(0) < left(5);
    }),
  );
  assert.deepEqual(new Set(starts), new Set([true]));
  // One with a user name, or of another kind, is text. Neither it nor a picture asks for anything.
  const text = await doc.locator("article").textContent();
  assert.ok(text.includes("a name (https://example.com@example.invalid/), a mail and a picture."));
  assert.equal(await page.locator("meta[http-equiv=x-dns-prefetch-control]").count(), 1);
  const opened = [];
  const context = page.context();
  const answer = async (route) => {
    opened.push(route.request().url());
    assert.equal(route.request().headers().referer, undefined);
    await route.fulfill({ contentType: "text/html", body: "<title>Elsewhere</title>" });
  };
  await context.route(/invalid/, answer);
  const link = doc.locator("a").first();
  for (const press of [() => link.click(), () => link.press("Enter")]) {
    const [tab] = await Promise.all([context.waitForEvent("page"), press()]);
    await tab.waitForURL(site);
    assert.equal(await tab.evaluate(() => window.opener), null);
    await tab.close();
  }
  // Text can be selected in it.
  await link.hover();
  const box = await link.boundingBox();
  await page.mouse.move(box.x + 2, box.y + 5);
  await page.mouse.down();
  await page.mouse.move(box.x + 40, box.y + 5, { steps: 4 });
  await page.mouse.up();
  assert.ok(await page.evaluate(() => getSelection().toString()));
  await page.evaluate(() => getSelection().removeAllRanges());
  assert.deepEqual(opened, [site, site]);
  await context.unroute(/invalid/, answer);
}

// Pages that link to each other are read from one end to the other.
async function readsPages(page, repo, agent, deleted) {
  const more = `\n\n[A deleted page](<../${encodeURI(deleted)}>), [a folder](more), [a bare one](bare).`;
  const files = {
    "guide/one.md": guide + more,
    "guide/more/README.md": "# More",
    "guide/bare/a": "a",
    "guide/two.md": next,
    "lines.txt": "line\n".repeat(60),
  };
  for (const name of ["more", "bare"]) mkdirSync(join(repo, "guide", name), { recursive: true });
  for (const [path, text] of Object.entries(files)) writeFileSync(join(repo, path), text);
  const items = [{ path: "guide/one.md" }];
  renameSync(join(repo, deleted), join(repo, "..", "deleted"));
  const code = { repo, head: "WORKTREE", base: "HEAD" };
  const review = agent("submit", { ...code, mode: "non_blocking", items });
  renameSync(join(repo, "..", "deleted"), join(repo, deleted));
  rmSync(join(repo, "guide"), { recursive: true });
  unlinkSync(join(repo, "lines.txt"));
  const elsewhere = [];
  const record = (request) => {
    const { protocol, origin } = new URL(request.url());
    // The frame loads its own picture from memory.
    if (protocol !== "blob:" && origin !== new URL(review.url).origin) elsewhere.push(origin);
  };
  page.on("request", record);
  await page.goto(review.url);
  const doc = page.locator(".document");
  const opens = (title) => doc.getByRole("heading", { name: title, exact: true }).waitFor();
  const link = (name) => doc.getByRole("link", { name, exact: true });
  const top = () => doc.evaluate((el) => el.scrollTop);
  const inView = (at) =>
    at.evaluate((el) => {
      const [{ top }, pane] = [el, el.closest(".document")].map((n) => n.getBoundingClientRect());
      return top >= pane.top - 1 && top < pane.bottom;
    });
  await opens("The guide");
  // A label can be read on a colour of the source, and all of it in a light scheme.
  const pixels = async (test, name = "Bright") => {
    const image = doc.getByRole("img", { name });
    await image.waitFor({ timeout: 11_000 });
    return image.evaluate((image, test) => {
      const c = new OffscreenCanvas(image.width, image.height);
      const ctx = c.getContext("2d");
      ctx.drawImage(image, 0, 0);
      const { data } = ctx.getImageData(0, 0, c.width, c.height);
      let found = 0;
      let opaque = 0;
      for (let i = 0; i < data.length; i += 4) {
        if (data[i + 3] < 250) continue;
        opaque++;
        const [r, g, b] = data.subarray(i, i + 3);
        if (test === "black" ? r + g + b < 60 : r + g + b > 480) found++;
      }
      return found / opaque;
    }, test);
  };
  for (const name of ["Bright", "Unfilled", "Region"])
    assert.ok((await pixels("black", name)) > 0.002, `${name}: the label is not dark`);
  // The number of a step can be read on its circle, which is 125 px from both edges.
  const number = () =>
    doc.getByRole("img", { name: "Numbered" }).evaluate((image) => {
      const c = new OffscreenCanvas(20, 20);
      const ctx = c.getContext("2d");
      ctx.drawImage(image, -240, -240);
      const { data } = ctx.getImageData(0, 0, 20, 20);
      const lights = [];
      for (let i = 0; i < data.length; i += 4) {
        const [r, g, b] = [...data.subarray(i, i + 3)].map((v) => (v / 255) ** 2.2);
        lights.push(0.2126 * r + 0.7152 * g + 0.0722 * b);
      }
      return (Math.max(...lights) + 0.05) / (Math.min(...lights) + 0.05);
    });
  assert.ok((await number()) > 2.5, `${await number()}: the number of a step`);
  await change(page, "viewer.color_scheme", "GitHub Light");
  const until = Date.now() + 5000;
  while ((await pixels("light")) < 0.7 && Date.now() < until) await page.waitForTimeout(50);
  assert.ok((await pixels("light")) >= 0.7, "the drawing is dark on a light page");
  while ((await pixels("light", "Numbered")) < 0.7 && Date.now() < until)
    await page.waitForTimeout(50);
  assert.ok((await number()) > 2.5, `${await number()}: the number of a step on a light page`);
  await change(page, "viewer.color_scheme", "One Dark");
  // A wide table uses the margins, breaks no word and keeps the lines of a cell.
  const width = async (at) => (await at.first().boundingBox()).width;
  const [table, prose] = [await width(doc.locator("table")), await width(doc.locator("p"))];
  assert.ok(table > prose + 100, `a table of ${table} px beside text of ${prose} px`);
  assert.equal(await doc.locator("td br").count(), 1);
  // A footnote is a number that leads to its text at the end.
  await link("1").click();
  const note = doc.locator("article > :last-child").getByText("The reason.");
  assert.ok((await top()) > 0 && (await inView(note)), "the footnote is not in view");
  await page.goBack();
  await page.waitForFunction(() => document.querySelector(".document")?.scrollTop === 0);
  // What does not lead anywhere says so, and the page stays.
  await link("a lost page").click();
  await page.getByText("guide/lost.md is not in this version").waitFor();
  // One that the change deleted is not there either.
  await link("A deleted page").click();
  await page.getByText(`${deleted} is not in this version`).waitFor();
  await opens("The guide");
  await link("a bare one").click();
  await page.getByText("guide/bare has no README.md").waitFor();
  await link("a folder").click();
  await opens("More");
  await page.goBack();
  await opens("The guide");
  await link("a secret").click();
  const outside = page.getByText("../../secret.md is outside this repository");
  await outside.waitFor();
  // It stays while a key closes something else, and goes with the next press.
  const summary = page.getByRole("region", { name: "Review summary" });
  await page.keyboard.press("i");
  await summary.waitFor();
  await page.keyboard.press("q");
  await summary.waitFor({ state: "hidden" });
  assert.ok(await outside.isVisible());
  await page.keyboard.press("q");
  await outside.waitFor({ state: "detached" });
  await opensWeb(page, doc);
  // Tab reaches a link. A heading in another file is in view there.
  await link("the next page").focus();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await opens("The end");
  assert.ok(await inView(doc.getByRole("heading", { name: "The end" })));
  await page.goBack();
  await opens("The guide");
  // A drag over a link selects its text, and a click on that text follows it.
  const { x, y, width: long, height } = await link("the next page").boundingBox();
  await page.mouse.move(x + 2, y + height / 2);
  await page.mouse.down();
  await page.mouse.move(x + long - 2, y + height / 2, { steps: 4 });
  await page.mouse.up();
  assert.match(await page.evaluate(() => getSelection().toString()), /next pag/);
  await page.waitForTimeout(200);
  await opens("The guide");
  await link("the next page").click();
  await opens("Two");
  assert.equal(await top(), 0);
  await page.goBack();
  await opens("The guide");
  await link("a line").click();
  await page.locator('.code[aria-label="lines.txt"] .row').nth(29).waitFor();
  await page.goBack();
  await opens("The guide");
  // Comments are on the source, and `c` and the button lead there.
  const source = page.locator('.code[aria-label="guide/one.md"]');
  const comment = page.locator("footer").getByRole("button", { name: "Comment", exact: true });
  const hint = page.getByText("Comments are on the source");
  const leads = async () => {
    await hint.waitFor();
    await source.locator(".row").first().waitFor();
    await page.waitForFunction(() => document.activeElement.matches(".code"));
  };
  await page.keyboard.press("c");
  await leads();
  await page.keyboard.press("m");
  await opens("The guide");
  await hint.waitFor({ state: "detached" });
  await comment.click();
  await leads();
  // A footnote that was gone to in the source is in view, though it is at the end here.
  await page.keyboard.press("Control+g");
  const line = guide.split("\n").findIndex((text) => text.startsWith("[^why]: ")) + 1;
  await page.getByRole("dialog", { name: "Go to line" }).locator("input").fill(`${line}`);
  await page.keyboard.press("Enter");
  await source.locator(".row.active").filter({ hasText: "The reason." }).waitFor();
  await page.keyboard.press("m");
  await opens("The guide");
  assert.ok(await inView(note), "the footnote that was marked is not in view");
  assert.deepEqual(elsewhere, []);
  page.off("request", record);
  agent("withdraw", { review_id: review.review_id });
}

export async function diagrams(page, root, { agent, path: plain }, window) {
  const repo = join(root, "thread-test");
  const path = "diagrams.md";
  writeFileSync(join(repo, path), file);
  writeFileSync(join(repo, "tall.md"), tall);
  const review = agent("submit", {
    repo,
    mode: "non_blocking",
    head: "WORKTREE",
    options: [
      {
        id: "go",
        label: "Continue",
        detail:
          "~~~mermaid\nflowchart LR\nStart --> Open --> Read --> Review --> Reply --> Done\n~~~",
      },
      { id: "wait", label: "Wait", detail: "Check the [steps](https://example.invalid/)." },
    ],
    summary: [
      "~~~mermaid\nstateDiagram-v2\n[*] --> Ready\n~~~",
      "~~~mermaid\nerDiagram\nREVIEW ||--o{ ITEM : contains\n~~~",
    ].join("\n\n"),
    items: [
      { path: plain, note: "~~~ts\nconst ready = true;\n~~~" },
      { path },
      { path: "tall.md" },
    ],
  });
  for (const name of [path, "tall.md"]) unlinkSync(join(repo, name));
  const requests = [];
  const stages = [];
  let start = 0;
  const add = (name) => {
    if (start && stages.length < 36) stages.push([name, Math.round(performance.now() - start)]);
  };
  // Neither the diagram nor the parser's diagnostics belong in a test log.
  const trace = (message) => {
    const step =
      /^diagram:(frame|error|policy|parsed|loaded|no-library|requested|decode|bitmap|drawing|fallback)$/.exec(
        message.text(),
      );
    if (step) add(step[1]);
  };
  const record = (request) => {
    const url = new URL(request.url());
    requests.push(url);
    if (url.pathname === "/diagram.html") add("fetch");
  };
  const finished = (request) => {
    if (request.url().endsWith("/diagram.html")) add("received");
  };
  page.on("request", record);
  page.on("requestfinished", finished);
  page.on("console", trace);
  try {
    await page.goto(review.items[0].url);
    await page.locator(".note pre").waitFor();
    assert.ok(!requests.some((r) => r.pathname.includes("diagram")));
    const capture = await page.addInitScript(traceJourneys);
    const tracing = await page.addInitScript(traceDiagram);
    start = performance.now();
    const [response] = await Promise.all([
      page.waitForResponse((r) => r.url().endsWith("/diagram.html")),
      page.goto(review.items[1].url),
    ]);
    const doc = page.locator(".document");
    const chartImage = doc.getByRole("img", { name: "Review process" });
    try {
      // Cold start allows five seconds each for the frame and the first
      // drawing. Allow one more second for the next visibility check.
      await chartImage.waitFor({ timeout: 11_000 });
    } catch (error) {
      // Distinguish a missing frame from a source fallback or a mislabeled
      // drawing. Keep the failure report independent of the document text.
      const state = await doc
        .evaluate(
          (el) => ({
            visibility: document.visibilityState,
            frame: !!document.querySelector(".diagram-frame"),
            drawings: el.querySelectorAll(".md-diagram canvas").length,
            named: !!el.querySelector('.md-diagram canvas[aria-label="Review process"]'),
            sources: el.querySelectorAll("pre").length,
          }),
          undefined,
          { timeout: 500 },
        )
        .catch(() => null);
      console.error(
        "Diagram load",
        response.status(),
        state,
        stages,
        requests.filter((r) => r.pathname === "/diagram.html").length,
      );
      throw error;
    }
    await tracing.dispose();
    await capture.dispose();
    const policy = response.headers()["content-security-policy"];
    assert.match(policy, /default-src 'none'/);
    assert.match(policy, /sandbox allow-scripts;/);
    assert.match(policy, /script-src 'sha256-/);
    assert.equal(await page.locator(".diagram-frame").getAttribute("sandbox"), "allow-scripts");
    // A hidden or offscreen frame lets Chromium background the renderer's
    // process. On macOS that made the first diagram miss its deadlines.
    assert.deepEqual(
      await page.locator(".diagram-frame").evaluate((frame) => {
        const style = getComputedStyle(frame);
        const box = frame.getBoundingClientRect();
        return {
          shown: style.visibility === "visible" && style.display !== "none",
          inViewport:
            box.width > 0 && box.height > 0 && box.top < innerHeight && box.left < innerWidth,
          transparent: style.opacity === "0",
          inert: frame.inert,
        };
      }),
      { shown: true, inViewport: true, transparent: true, inert: true },
    );
    const diagram = doc.locator(".md-diagram").first();
    assert.equal(await diagram.getAttribute("data-lines"), "3-8");
    assert.ok(
      await chartImage.evaluate((image) => {
        const c = document.createElement("canvas");
        const ctx = c.getContext("2d");
        ctx.drawImage(image, 0, 0);
        return ctx.getImageData(0, 0, c.width, c.height).data.some((v) => v);
      }),
    );
    await diagram.locator("summary").click();
    await diagram.locator("pre").waitFor();
    assert.equal(await diagram.locator("pre").textContent(), chart);
    await diagram.locator("summary").click();
    await doc.locator("blockquote canvas").waitFor();
    await doc.locator(":scope > article > pre").filter({ hasText: "A -->" }).waitFor();
    await doc.locator("pre span").filter({ hasText: "answer" }).first().waitFor();
    await checkJourneys(page, doc);
    assert.equal(await doc.locator("svg,iframe,a,img,script").count(), 0);
    await page.getByRole("button", { name: "Summary", exact: true }).click();
    // Summary also renders the response option. Closing it mid-draw
    // cancels the renderer before the dialog can reuse it.
    const summary = page.locator(".summary");
    // The first two push the option down when they are drawn.
    await summary.locator(".md-diagram canvas").nth(1).waitFor();
    await summary.locator(".option").first().scrollIntoViewIfNeeded();
    await summary.locator(".md-diagram canvas").nth(2).waitFor();
    await page.keyboard.press("Escape");
    await page.keyboard.press("r");
    const answer = page.locator("dialog .option").filter({ hasText: "Continue" });
    const view = answer.locator(".diagram-view");
    await view.locator("canvas").waitFor();
    assert.ok(
      await view.evaluate((el) => {
        const contents = el.closest(".contents");
        el.scrollLeft = el.scrollWidth;
        return el.scrollLeft > 0 && contents.scrollWidth <= contents.clientWidth + 1;
      }),
      "only the diagram should scroll sideways in a response option",
    );
    // A link inside a button would be a second thing to press there.
    await page.locator("button.option").filter({ hasText: "steps (https://example." }).waitFor();
    assert.equal(await page.locator("button.option a").count(), 0);
    await page.keyboard.press("1");
    assert.equal(await answer.getAttribute("aria-pressed"), "true");
    await page.keyboard.press("Escape");
    // The source opens at the place in view.
    await doc.evaluate((el) => el.scrollTo(0, 0));
    await page.keyboard.press("m");
    await page
      .locator(".code .source")
      .filter({ hasText: /^~~~MeRmAiD$/ })
      .waitFor();
    assert.equal(await doc.locator("canvas").count(), 0);
    assert.equal(requests.filter((r) => r.pathname === "/diagram.html").length, 1);
    assert.ok(!requests.some((r) => r.hostname === "example.invalid"));
    if (window) await keepsPlace(page, review.items[2].url, window);
    else await readsPages(page, repo, agent, plain);
  } finally {
    page.off("request", record);
    page.off("requestfinished", finished);
    page.off("console", trace);
    agent("withdraw", { review_id: review.review_id });
  }
}
