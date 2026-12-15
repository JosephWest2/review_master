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
