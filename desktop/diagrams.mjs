import assert from "node:assert/strict";
import { unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";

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
    if (i === 1) {
      const view = figure.locator(".diagram-view");
      await view.evaluate((el) => {
        el.style.width = "320px";
      });
      await figure.getByText("Fit width").click();
      assert.ok(await view.evaluate((el) => el.scrollWidth <= el.clientWidth + 1));
      await figure.getByText("Enlarge").click();
      assert.ok(await view.evaluate((el) => el.scrollWidth > el.clientWidth));
    }
  }
  await doc.getByText("After journey").scrollIntoViewIfNeeded();
  await doc.getByRole("img", { name: "Still working" }).waitFor();
  for (const source of invalid) {
    const fallback = doc.locator("article > pre").filter({ hasText: source.trim() });
    assert.equal(await fallback.textContent(), source);
  }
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

// Inspect the paths inside the test frame before they become pixels. A
// nonempty bitmap alone cannot tell us whether the last arrow disappeared.
async function checkFlowchartEdges(page) {
  const result = await page
    .frameLocator(".diagram-frame")
    .locator("body")
    .evaluate(async () => {
      const serialize = XMLSerializer.prototype.serializeToString;
      let actual;
      try {
        XMLSerializer.prototype.serializeToString = function (node) {
          if (node.tagName === "svg") {
            const edges = node.querySelectorAll("path.flowchart-link");
            actual = {
              paths: Array.from(edges).filter((edge) => edge.getTotalLength() > 0).length,
              labels: Array.from(node.querySelectorAll(".edgeLabel"), (label) => label.textContent)
                .filter(Boolean)
                .sort(),
            };
          }
          return serialize.call(this, node);
        };
        async function drawEdges(source) {
          actual = undefined;
          const chart = await window.draw(source);
          chart.bitmap.close();
          return actual;
        }
        const group = await drawEdges(
          "flowchart LR\nsubgraph P[Parent]\na --> b\nend\na -->|notify| P",
        );
        const loops = await drawEdges("flowchart LR\na -->|notify| a\na -->|again| a");
        const flat = await window.draw("flowchart LR\na --> b");
        flat.bitmap.close();
        const layout = window.mermaid.mermaidAPI.getConfig().layout;
        // Mind maps select their own layout when no override is supplied.
        const tree = await window.draw("mindmap\n root\n  Name\n  Second");
        tree.bitmap.close();
        return { group, loops, layout };
      } finally {
        XMLSerializer.prototype.serializeToString = serialize;
      }
    });
  assert.deepEqual(result, {
    group: { paths: 2, labels: ["notify"] },
    loops: { paths: 2, labels: ["again", "notify"] },
    layout: "dagre",
  });
}

export async function diagrams(page, root, { agent, path: plain }) {
  const repo = join(root, "thread-test");
  const path = "diagrams.md";
  writeFileSync(join(repo, path), file);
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
      { id: "wait", label: "Wait", detail: "Check the **remaining** steps." },
    ],
    summary: [
      "~~~mermaid\nstateDiagram-v2\n[*] --> Ready\n~~~",
      "~~~mermaid\nerDiagram\nREVIEW ||--o{ ITEM : contains\n~~~",
    ].join("\n\n"),
    items: [{ path: plain, note: "~~~ts\nconst ready = true;\n~~~" }, { path }],
  });
  unlinkSync(join(repo, path));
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
    await page.keyboard.press("1");
    assert.equal(await answer.getAttribute("aria-pressed"), "true");
    await page.keyboard.press("Escape");
    await checkFlowchartEdges(page);
    await page.keyboard.press("m");
    await page
      .locator(".code .source")
      .filter({ hasText: /^~~~MeRmAiD$/ })
      .waitFor();
    assert.equal(await doc.locator("canvas").count(), 0);
    assert.equal(requests.filter((r) => r.pathname === "/diagram.html").length, 1);
    assert.ok(!requests.some((r) => r.hostname === "example.invalid"));
  } finally {
    page.off("request", record);
    page.off("requestfinished", finished);
    page.off("console", trace);
    agent("withdraw", { review_id: review.review_id });
  }
}
