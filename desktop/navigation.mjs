import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export function codeFixture(root, env, rvw) {
  const repo = join(root, "follow");
  mkdirSync(repo);
  const options = { cwd: repo, env, encoding: "utf8" };
  const git = (...args) =>
    execFileSync(
      "git",
      ["-c", "user.name=Example", "-c", "user.email=test@example.invalid", ...args],
      options,
    );
  git("init", "-q", "-b", "main");
  const file = (path, body) => writeFileSync(join(repo, path), body);
  file("extra.ts", "export function find() {}\nexport function only() {}\n");
  file("more.ts", "export function find() {}\n");
  file("uses.ts", `import { compute } from './lib';\n${"compute(1);\n".repeat(67)}`);
  for (const n of [1, 2]) {
    file(
      "lib.ts",
      `${"\n".repeat(n)}export function compute(value: number) {\n  return value + ${n};\n}\n`,
    );
    file(
      "main.ts",
      [
        "import * as math from './lib';",
        "import { remote } from 'external';",
        "function run(input: number, obj: any) {",
        "  const local = input;",
        `  /* 🍐 */ math.compute(local + ${n});`,
        "  obj.find();",
        "  obj.only();",
        "remote();",
        "}",
        "",
      ].join("\n"),
    );
    git("add", ".");
    git("commit", "-qm", "Change calculation");
    if (n === 1) git("branch", "earlier");
  }
  const submission = {
    repo,
    title: "Follow code",
    mode: "non_blocking",
    head: "HEAD",
    base: "earlier",
    items: [{ path: "main.ts" }, { path: "more.ts" }],
  };
  const review = JSON.parse(
    execFileSync(rvw, ["submit", "--json", "--input", "-"], {
      ...options,
      env: { ...env, RVW_SESSION: "sample" },
      input: JSON.stringify(submission),
    }),
  );
  function withdraw() {
    execFileSync(rvw, ["withdraw", "--json", "--input", "-"], {
      ...options,
      env: { ...env, RVW_SESSION: "sample" },
      input: JSON.stringify({ review_id: review.review_id }),
    });
  }
  return { repo, review, withdraw };
}

export async function point(page, line, name, side = "head") {
  const source = page
    .locator(`.code [data-side=${side}] .source`)
    .filter({ hasText: line })
    .first();
  const [x, y] = await source.evaluate((node, name) => {
    const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    for (let text = walker.nextNode(); text; text = walker.nextNode()) {
      const i = text.data.indexOf(name);
      if (i < 0) continue;
      const range = document.createRange();
      range.setStart(text, i);
      range.setEnd(text, i + name.length);
      const box = range.getBoundingClientRect();
      return [box.left + box.width / 2, box.top + box.height / 2];
    }
    throw Error("No such name in source");
  }, name);
  await page.mouse.move(x, y);
  await page.waitForFunction(
    ({ name, side }) => {
      const range = CSS.highlights.get("follow")?.values().next().value;
      return (
        range?.toString() === name &&
        range.startContainer.parentElement.closest(".cell").dataset.side === side
      );
    },
    { name, side },
  );
  return [x, y];
}

export async function followNames(page) {
  const press = (key) => page.keyboard.press(key);
  const marked = (name) =>
    page.waitForFunction(
      (name) => CSS.highlights.get("follow")?.values().next().value?.toString() === name,
      name,
    );
  const active = (path, side, line) =>
    page
      .locator(
        `.code[aria-label="${path}"] .row.active[data-active=${side}] [data-side=${side}] .number`,
      )
      .filter({ hasText: new RegExp(`^${line}$`) })
      .first()
      .waitFor();
  const requests = [];
  const listen = (req) => {
    if (req.url().endsWith("/owner/navigation")) requests.push(req.postDataJSON().action);
  };
  page.on("request", listen);
  try {
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
    await press("s");
    await point(page, "math.compute", "compute", "base");
    await page.locator(".signature").filter({ hasText: "function compute" }).waitFor();
    await press("v");
    await page.locator(".peek").filter({ hasText: "return value + 1" }).waitFor();
    await point(page, "math.compute", "local", "head");
    await page.getByRole("button", { name: "Open definition" }).click();
    await active("lib.ts", "base", 2);
    await page.goBack();
    await active("main.ts", "base", 5);
    await marked("compute");
    await press("g");
    await active("lib.ts", "base", 2);
    await press("Alt+ArrowLeft");
    await active("main.ts", "base", 5);
    await press("s");
    await page.locator(".code:not(.split) .source").first().waitFor();
    await press("Alt+ArrowRight");
    await active("lib.ts", "base", 2);
    assert.ok(await page.locator(".code.split").isVisible());
    await marked("compute");
    await point(page, "return value", "value");
    await press("g");
    await active("lib.ts", "head", 3);
    const banner = page.locator(".banner");
    assert.equal(await banner.textContent(), "Scoped · head · line 3");
    await page.goBack();
    await active("lib.ts", "head", 4);
    await marked("value");
    assert.equal(await banner.count(), 0);
    await page.goForward();
    await active("lib.ts", "head", 3);
    await marked("value");
    assert.equal(await banner.textContent(), "Scoped · head · line 3");
    await page.locator(".item.current").filter({ hasText: "main.ts" }).waitFor();
    await press("b");
    await page.mouse.dblclick(...(await point(page, "math.compute", "compute")));
    await point(page, "math.compute", "local");
    await press("g");
    await active("lib.ts", "head", 3);
    await page.goBack();
    await active("main.ts", "head", 5);
    await marked("compute");
    await press("g");
    await active("lib.ts", "head", 3);
    await page.goBack();
    await active("main.ts", "head", 5);
    await point(page, "math.compute", "compute");
    const mod = process.platform === "darwin" ? "Meta" : "Control";
    await page.keyboard.down(mod);
    await page.mouse.down();
    await page.mouse.up();
    await page.keyboard.up(mod);
    await active("lib.ts", "head", 3);
    assert.ok(!requests.includes("definition"));
    await page.goBack();
    await active("main.ts", "head", 5);
    await point(page, "math.compute", "local");
    await press("g");
    await active("main.ts", "head", 4);
    await press("ArrowRight");
    await press("g");
    await active("main.ts", "head", 3);
    await page
      .locator("[data-side=head]")
      .filter({ hasText: "remote()" })
      .locator(".number")
      .hover();
    assert.equal(await page.evaluate(() => CSS.highlights.has("follow")), false);
    await point(page, "remote()", "remote");
    await press("g");
    await page
      .locator(".followMessage")
      .filter({ hasText: "Defined outside this repository" })
      .waitFor();
    for (const [name, n] of [
      ["find", 2],
      ["only", 1],
    ]) {
      await point(page, `obj.${name}`, name);
      await press("g");
      await page.locator(".locations .provenance").filter({ hasText: "Best matches" }).waitFor();
      assert.equal(await page.locator(".results button").count(), n);
      assert.equal(await page.locator(".code").getAttribute("aria-label"), "main.ts");
      await page.getByRole("button", { name: "Close locations" }).click();
    }
    await page.mouse.dblclick(...(await point(page, "math.compute", "compute")));
    await point(page, "math.compute", "local");
    await press("w");
    await page.locator(".locations .provenance").filter({ hasText: "Syntactic uses" }).waitFor();
    const hits = await page.locator(".results button").allTextContents();
    assert.match(hits[0], /Changed/);
    assert.match(hits[1], /uses\.ts/);
    const more = page.getByRole("button", { name: "More uses" });
    await more.click();
    await page.locator(".locationHeader").getByText("69", { exact: true }).waitFor();
    await press("Shift+F8");
    await active("uses.ts", "head", 68);
    await page.goBack();
    await active("main.ts", "head", 5);
    await marked("compute");
    await page.goForward();
    await active("uses.ts", "head", 68);
    await marked("compute");
    await press("Shift+F8");
    await active("uses.ts", "head", 67);
    await page.goBack();
    await active("uses.ts", "head", 68);
    assert.match(await banner.textContent(), /Syntactic uses · head · line 68/);
    await page.goForward();
    await active("uses.ts", "head", 67);
    assert.match(await banner.textContent(), /Syntactic uses · head · line 67/);
    await page.getByRole("button", { name: "Close locations" }).click();
    await press("b");
    await page.locator('.code[aria-label="main.ts"] .source').first().waitFor();
  } finally {
    page.off("request", listen);
  }
}

// Keep the same file open while changing the snapshots behind it.
export async function followExploration(page, { repo, review }) {
  const press = (key) => page.keyboard.press(key);
  const at = async (name, ref) => {
    const picker = page.getByRole("button", { name, exact: true });
    await picker.click();
    const search = page.getByPlaceholder("Search…");
    await search.fill(ref);
    await search.press("Enter");
    await picker.filter({ hasText: ref }).waitFor();
  };
  const peek = async (side, n) => {
    await point(page, "math.compute", "compute", side);
    await press("v");
    await page
      .locator(".peek")
      .filter({ hasText: `return value + ${n}` })
      .waitFor();
    await press("Escape");
  };
  await at("At", "earlier");
  await at("Compare with", "main");
  await page.locator(".code.split").waitFor();
  await peek("base", 2);
  await peek("head", 1);
  assert.equal(new URL(page.url()).pathname.split("/")[2], review.review_id);

  const id = await page.evaluate(
    async (path) => {
      const { owner } = await import("/session.js");
      const response = await owner("explore", { path });
      return (await response.json()).exploration_id;
    },
    join(repo, "main.ts"),
  );
  assert.match(id, /^[a-f0-9]{64}$/);
  await page.goto(`${new URL(page.url()).origin}/#explore=${id}`);
  await page.getByRole("button", { name: "Compare with" }).filter({ hasText: "None" }).waitFor();
  await peek("head", 2);
  await at("Compare with", "earlier");
  await page.locator(".code .base").first().waitFor();
  await peek("base", 1);
  await press("z");
  await page.getByRole("button", { name: "Whole file" }).waitFor();
  await point(page, "math.compute", "compute", "base");
  await press("g");
  await page.locator('.code[aria-label="lib.ts"] .row.active[data-active=base]').waitFor();
  await page.goBack();
  await page.getByRole("button", { name: "Whole file" }).waitFor();
  await page.locator('.code[aria-label="main.ts"] .row.active[data-active=base]').waitFor();
  await press("z");
  await page.getByRole("button", { name: "Changes only" }).waitFor();
  await press("d");
  await page.getByRole("button", { name: "Compare with" }).filter({ hasText: "None" }).waitFor();
  await point(page, "math.compute", "compute");
  const previous = page.url();
  // A live change outside this file replaces its answers, too.
  writeFileSync(
    join(repo, "lib.ts"),
    "export function compute(value: number) { return value + 3; }\n",
  );
  await page.waitForURL((url) => url.hash.startsWith("#explore=") && url.href !== previous, {
    timeout: 10000,
  });
  await peek("head", 3);
}

// Split a real file response before the pointed name, then pause a
// subsequent lookup until the pointer has moved to another identifier.
export async function lateAnswers(page, review) {
  let resumed = false;
  const file = "**/owner/file_rows";
  const navigation = "**/owner/navigation";
  const pause = Promise.withResolvers();
  const release = Promise.withResolvers();
  await page.route(file, async (route) => {
    const input = route.request().postDataJSON();
    if (!input.navigation || input.path !== "main.ts") return route.continue();
    const response = await route.fetch();
    const [rows, tail] = (await response.text()).trim().split("\n");
    const links = JSON.parse(tail);
    links.head = { links: [], pending: true, incomplete: true, next: null };
    await route.fulfill({ response, body: `${rows}\n${JSON.stringify(links)}\n` });
  });
  await page.route(navigation, async (route) => {
    const { action, side, offset } = route.request().postDataJSON();
    if (action === "links" && side === "head") {
      if (offset) {
        resumed = true;
        return route.continue();
      }
      const response = await route.fetch();
      const batch = await response.json();
      if (!batch.pending) {
        batch.links = batch.links.slice(0, 2);
        batch.next = 2;
      }
      return route.fulfill({ response, json: batch });
    }
    if (action === "definition") {
      const response = await route.fetch();
      pause.resolve();
      await release.promise;
      return route.fulfill({ response });
    }
    return route.continue();
  });
  try {
    await page.goto(review.items[0].url);
    await point(page, "obj.find", "find");
    assert.equal(resumed, true);
    await page.keyboard.press("g");
    await pause.promise;
    await point(page, "math.compute", "compute");
    release.resolve();
    await page.keyboard.press("v");
    await page.locator(".peek").filter({ hasText: "return value + 2" }).waitFor();
    assert.equal(await page.locator(".locations").count(), 0);
    await page.keyboard.press("Escape");
    await page.mouse.dblclick(
      ...(await page.evaluate(() => {
        const rect = CSS.highlights.get("follow").values().next().value.getBoundingClientRect();
        return [rect.x + rect.width / 2, rect.y + rect.height / 2];
      })),
    );
    await point(page, "math.compute", "local");
    await page.keyboard.press("g");
    await page.locator('.code[aria-label="lib.ts"] .row.active[data-active=head]').waitFor();
  } finally {
    release.resolve();
    await page.unroute(file);
    await page.unroute(navigation);
  }
}
