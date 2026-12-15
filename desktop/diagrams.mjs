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
  performance.mark("frame");
  window.addEventListener("error", () => performance.mark("error"));
  document.addEventListener("securitypolicyviolation", () => performance.mark("policy"));
  window.addEventListener("load", () => performance.mark("loaded"));
  window.addEventListener("message", () => performance.mark("requested"));
  const decode = HTMLImageElement.prototype.decode;
  HTMLImageElement.prototype.decode = function () {
    performance.mark("decode");
    return decode.call(this);
  };
  const bitmap = window.createImageBitmap;
  window.createImageBitmap = function (...args) {
    performance.mark("bitmap");
    return bitmap.apply(this, args);
  };
  const send = MessagePort.prototype.postMessage;
  MessagePort.prototype.postMessage = function (...args) {
    performance.mark(args[0]?.bitmap instanceof ImageBitmap ? "drawing" : "fallback");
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
    summary: [
      "~~~mermaid\nstateDiagram-v2\n[*] --> Ready\n~~~",
      "~~~mermaid\nerDiagram\nREVIEW ||--o{ ITEM : contains\n~~~",
    ].join("\n\n"),
    items: [{ path: plain, note: "~~~ts\nconst ready = true;\n~~~" }, { path }],
  });
  unlinkSync(join(repo, path));
  const requests = [];
  const record = (request) => requests.push(new URL(request.url()));
  page.on("request", record);
  try {
    await page.goto(review.items[0].url);
    await page.locator(".note pre").waitFor();
    assert.ok(!requests.some((r) => r.pathname.includes("diagram")));
    const trace = await page.addInitScript(traceDiagram);
    const [response] = await Promise.all([
      page.waitForResponse((r) => r.url().endsWith("/diagram.html")),
      page.goto(review.items[1].url),
    ]);
    const doc = page.locator(".document");
    const chartImage = doc.getByRole("img", { name: "Review process" });
    try {
      await chartImage.waitFor();
    } catch (error) {
      // Distinguish a missing frame from a source fallback or a mislabeled
      // drawing. Keep the failure report independent of the document text.
      const state = await doc
        .evaluate(
          (el) => ({
            visibility: document.visibilityState,
            frame: !!document.querySelector(".diagram-frame"),
            drawings: el.querySelectorAll(".md-diagram canvas").length,
            sources: el.querySelectorAll("pre").length,
          }),
          undefined,
          { timeout: 500 },
        )
        .catch(() => null);
      const stages = await page
        .frameLocator(".diagram-frame")
        .locator("html")
        .evaluate(
          () => {
            const names = [
              "frame",
              "policy",
              "error",
              "loaded",
              "requested",
              "decode",
              "bitmap",
              "drawing",
              "fallback",
            ];
            return {
              ready: document.readyState,
              library: !!window.mermaid,
              steps: performance
                .getEntriesByType("mark")
                .filter((m) => names.includes(m.name))
                .slice(0, 24)
                .map((m) => m.name + " " + Math.round(m.startTime)),
            };
          },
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
    await trace.dispose();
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
    await page.locator(".summary .md-diagram canvas").nth(1).waitFor();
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
    agent("withdraw", { review_id: review.review_id });
  }
}
