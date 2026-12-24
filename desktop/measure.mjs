import assert from "node:assert/strict";

// Opt in with RVW_MEASURE_CLIENT=1 make desktop-test. Use the same disposable
// daemon and browser as the tests, and new paths so no rows can be cached.
export async function measure(page, { repo, git, put, agent, run }) {
  const files = ["start.rs", "next.rs", "gap", "cold.rs", "scroll.rs"];
  for (const path of files) {
    const n = path === "scroll.rs" ? 4000 : path === "gap" ? 1 : 1000;
    put(
      path,
      Array.from(
        { length: n },
        (_, i) => `// ${path} · Count fruit in basket ${i}
fn add_${i}(count: usize) -> usize {
    let total = count + 1;
    total
}
`,
      ).join(""),
    );
  }
  put(
    "guide-long.md",
    Array.from(
      { length: 500 },
      (_, i) => `### Section ${i}\n\nRead **this** passage carefully.\n\n`,
    ).join(""),
  );
  files.push("keep", "guide-long.md");
  git("add", ...files);
  // Build a 50,000-path tree without creating thousands of working files.
  const fill = 50000 - git("ls-files", "-z").split("\0").length + 1;
  const oid = git("rev-parse", ":keep");
  run(
    "git",
    ["update-index", "--index-info"],
    Array.from({ length: fill }, (_, i) => `100644 ${oid}\tbulk/${i}.txt\n`).join(""),
  );
  git("commit", "-qm", "Sample files");
  const receipt = agent("submit", {
    repo,
    head: git("rev-parse", "HEAD"),
    title: "Viewer timing",
    mode: "non_blocking",
    items: files.map((path, i) => ({ id: `timing${i}`, path })),
  });
  const seen = new Set();
  page.on("request", (req) => {
    if (req.url().endsWith("/owner/file_rows")) seen.add(req.postDataJSON().path);
  });
  // Element Timing reports text paint and presentation. A DOM insertion,
  // the load event and a requestAnimationFrame callback all precede paint.
  await page.addInitScript(() => {
    localStorage.removeItem("rvw.wrap");
    window.timing = {};
    const tagged = new Set();
    new MutationObserver(() => {
      const path = document.querySelector(".path")?.title;
      const text = document.querySelector(".row .source,.document h3");
      if (!path || !text || tagged.has(path)) return;
      tagged.add(path);
      // Text is reported for its block: the ink, or its box when wrapped.
      for (const el of [text, text.querySelector(".ink")]) el?.setAttribute("elementtiming", path);
    }).observe(document, { childList: true, subtree: true });
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) {
        window.timing[e.identifier] = { paint: e.paintTime, present: e.renderTime };
      }
    }).observe({ type: "element", buffered: true });
  });
  // Observe the reply before opening the link. Prefetch can finish before
  // the browser delivers the element timing entry for the initial file.
  const tree = page.waitForResponse(
    (r) => r.url().endsWith("/owner/file_tree") && r.request().postDataJSON().offset === 0,
    { timeout: 30000 },
  );
  const prefetched = page.waitForResponse(
    (res) =>
      res.url().endsWith("/owner/file_rows") && res.request().postDataJSON().path === files[1],
  );
  async function timing(i) {
    const start =
      i === 0
        ? 0
        : await page.evaluate((i) => {
            const link = document.querySelector(`[data-item=timing${i}] .itemLink`);
            const t = performance.now();
            link.click();
            return t;
          }, i);
    await page.waitForFunction((path) => window.timing[path]?.present > 0, files[i]);
    const { paint, present } = await page.evaluate((path) => window.timing[path], files[i]);
    console.log(files[i], "paint ms", paint - start, "presented ms", present - start);
  }
  await page.goto(receipt.url);
  await timing(0);
  await (await prefetched).finished();
  await page.evaluate(
    () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
  );
  await timing(1);
  assert.equal((await (await tree).json()).total, 50000);
  await page.waitForFunction(
    () => !document.querySelector(".files .hint")?.textContent.includes("Loading"),
    null,
    { timeout: 30000 },
  );
  assert.ok(!seen.has(files[3]));
  await timing(3);
  await timing(4);
  const session = await page.context().newCDPSession(page);
  const events = [];
  session.on("Tracing.dataCollected", ({ value }) => events.push(...value));
  await session.send("Tracing.start", { categories: "devtools.timeline" });
  const { intervals, blanks } = await page.evaluate(async () => {
    const code = document.querySelector(".code");
    const { top, left } = code.getBoundingClientRect();
    let blanks = 0;
    const stamps = [];
    for (let i = 0; i <= 240; i++) {
      stamps.push(await new Promise((resolve) => requestAnimationFrame(resolve)));
      if (!document.elementFromPoint(left + 180, top + 100)?.closest(".row")) blanks++;
      code.scrollTop += 180;
    }
    return { intervals: stamps.slice(1).map((t, i) => t - stamps[i]), blanks };
  });
  const end = new Promise((resolve) => session.once("Tracing.tracingComplete", resolve));
  await session.send("Tracing.end");
  await end;
  await session.detach();
  const scrolls = events.filter(
    (e) => e.name === "EventDispatch" && e.args.data?.type === "scroll" && e.dur,
  );
  assert.ok(scrolls.length);
  const names = new Set(["EventDispatch", "Layout", "UpdateLayoutTree", "PrePaint", "Paint"]);
  const main = events
    .filter((e) => names.has(e.name) && e.tid === scrolls[0].tid && e.dur)
    .sort((a, b) => a.ts - b.ts);
  // Union nested spans so synchronous layout during dispatch is counted once.
  const processing = scrolls.map((e, i) => {
    const until = scrolls[i + 1]?.ts ?? e.ts + 16667;
    let work = 0,
      end = e.ts;
    for (const span of main) {
      if (span.ts < e.ts) continue;
      if (span.ts >= until) break;
      work += Math.max(0, span.ts + span.dur - Math.max(end, span.ts));
      end = Math.max(end, span.ts + span.dur);
    }
    return work / 1000;
  });
  function stats(ms) {
    ms.sort((a, b) => a - b);
    return {
      n: ms.length,
      median: ms[Math.floor(ms.length / 2)],
      p95: ms[Math.floor(ms.length * 0.95)],
      max: ms.at(-1),
    };
  }
  console.log({ blanks, processing: stats(processing), intervals: stats(intervals) });
  assert.ok(!seen.has(files[6]));
  await timing(6);
}
