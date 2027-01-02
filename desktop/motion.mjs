import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { change, changeAndRead, motion, schemes } from "./installation.mjs";
import { point } from "./navigation.mjs";
import { settles } from "./responses.mjs";

const settings = (page) => page.getByRole("dialog", { name: "Settings", exact: true });
const gear = (page) => page.locator(".top .settingsButton");

function review(root, env, rvw) {
  const repo = join(root, "bakery");
  mkdirSync(join(repo, "src"), { recursive: true });
  const options = {
    cwd: repo,
    env: { ...env, RVW_SESSION: "motion-test" },
    encoding: "utf8",
  };
  const run = (binary, args, input) => execFileSync(binary, args, { ...options, input });
  const git = (...args) =>
    run("git", ["-c", "user.name=Example", "-c", "user.email=test@example.invalid", ...args]);
  git("init", "-q", "-b", "main");
  for (let i = 0; i < 40; i++) writeFileSync(join(repo, `src/loaf${i}.txt`), `Loaf ${i}\n`);
  git("add", ".");
  git("commit", "-qm", "Loaves");
  writeFileSync(join(repo, "src/bun.js"), "const rye = 1;\nconst loaf = rye;\n");
  const body = {
    repo,
    base: "HEAD",
    head: "WORKTREE",
    mode: "non_blocking",
    summary: "Two loaves.",
  };
  const lines = [
    [1, 1],
    [2, 2],
  ];
  const items = [{ path: "src/bun.js", lines }, { path: "src/loaf1.txt" }];
  const input = JSON.stringify({ ...body, items });
  const { review_id, url } = JSON.parse(run(rvw, ["submit", "--json", "--input", "-"], input));
  const withdraw = () => run(rvw, ["withdraw", "--input", "-"], JSON.stringify({ review_id }));
  return { url, withdraw };
}

// These light up as a whole, for their first button too.
const kinds = [".item", ".rangeRow", ".entry", ".repository"];
const rows = `:is(${kinds})`;

// Lists what takes a click but looks the same under the pointer.
async function plain(page, cdp) {
  await page.evaluate((rows) => {
    const top = [...document.querySelectorAll("dialog[open]")].at(-1) ?? document;
    const known = 'button, select, summary, [type="checkbox"], [type="color"], .pressable';
    const pointer = (el) => getComputedStyle(el).cursor === "pointer";
    for (const el of top.querySelectorAll("*")) {
      // A row that has lost its class is one that does not light up.
      const found =
        el.matches(rows) || el.matches(known) || (pointer(el) && !pointer(el.parentElement));
      // A label's box shows the change. The backdrop only closes the panel,
      // and the overview has its own cursor.
      if (!found || el.matches("label:not(.pressable), .scrim, .marks, :disabled")) continue;
      if (el.matches(`${rows} > button:first-of-type`)) continue;
      if (el.checkVisibility() && !el.closest("[inert]")) el.dataset.control = "";
    }
  }, rows);
  const fills = () =>
    page.evaluate((rows) => {
      const paint = new OffscreenCanvas(1, 1).getContext("2d");
      return [...document.querySelectorAll("[data-control]")].map((el) => {
        const parents = [];
        for (let at = el; at; at = at.parentElement) parents.unshift(at);
        for (const at of parents) {
          paint.fillStyle = getComputedStyle(at).backgroundColor;
          paint.fillRect(0, 0, 1, 1);
        }
        return {
          name: `${el.localName}.${el.className} ${el.ariaLabel ?? el.textContent.trim()}`,
          fill: [...paint.getImageData(0, 0, 1, 1).data],
          pointer: getComputedStyle(el).cursor === "pointer",
          row: rows.find((row) => el.matches(row)),
        };
      });
    }, kinds);
  const { root } = await cdp.send("DOM.getDocument", { depth: 0 });
  const force = async (selector, forcedPseudoClasses) => {
    const { nodeIds } = await cdp.send("DOM.querySelectorAll", { nodeId: root.nodeId, selector });
    for (const nodeId of nodeIds)
      await cdp.send("CSS.forcePseudoState", { nodeId, forcedPseudoClasses });
  };
  // A row is lit before the pointer is on a button in it, and stays so while that
  // is pressed.
  const dark = await fills();
  await force(rows, ["hover"]);
  const rest = await fills();
  await force(rows, ["hover", "active"]);
  const down = await fills();
  await force("[data-control]", ["hover"]);
  const hover = await fills();
  await force(`[data-control]:not(${rows})`, ["hover", "active"]);
  const press = await fills();
  await force(`[data-control], ${rows}`, []);
  await page.evaluate(() => {
    for (const el of document.querySelectorAll("[data-control]")) delete el.dataset.control;
  });
  const close = (a, b) => a.fill.reduce((sum, v, i) => sum + Math.abs(v - b.fill[i]), 0) < 12;
  const same = rest.filter((el, i) => {
    const [off, over, pressed] = el.row ? [dark[i], el, down[i]] : [el, hover[i], press[i]];
    // Only what is in a row takes a click.
    return el.pointer === !!el.row || close(off, over) || close(over, pressed);
  });
  const found = new Set(rest.map(({ row }) => row));
  return { count: rest.length, same: same.map(({ name }) => name), found };
}

// Lists the parts of controls whose colour is not as far on its way as the fill behind
// them, halfway through a change. A part that jumps is ahead. One that eases after a
// colour it inherits is behind, as its own transition starts only then.
async function uneven(page, cdp) {
  const { root } = await cdp.send("DOM.getDocument", { depth: 0 });
  const selector = `button, select, summary, .pressable, ${rows}`;
  const { nodeIds } = await cdp.send("DOM.querySelectorAll", { nodeId: root.nodeId, selector });
  // The pointer is on a button and its row at once. Here a row comes after its buttons,
  // as they would take its colour first and have nothing left to ease.
  nodeIds.reverse();
  const force = (forcedPseudoClasses) =>
    Promise.all(
      nodeIds.map((nodeId) =>
        cdp.send("CSS.forcePseudoState", { nodeId, forcedPseudoClasses }).catch((e) => {
          // A notice can have gone by itself.
          if (!/Could not find node/.test(e.message)) throw e;
        }),
      ),
    );
  const look = (at) =>
    page.evaluate(
      ([selector, at]) => {
        const eases = () => document.getAnimations().filter((a) => a instanceof CSSTransition);
        if (at === "middle")
          for (const a of eases()) a.currentTime = a.effect.getComputedTiming().duration / 2;
        // Where one ends, another can start.
        else for (let all = eases(); all.length; all = eases()) for (const a of all) a.finish();
        const paint = new OffscreenCanvas(1, 1).getContext("2d", { willReadFrequently: true });
        const pixel = (color) => {
          paint.clearRect(0, 0, 1, 1);
          paint.fillStyle = color;
          paint.fillRect(0, 0, 1, 1);
          const [r, g, b, a] = paint.getImageData(0, 0, 1, 1).data;
          return [(r * a) / 255, (g * a) / 255, (b * a) / 255, a];
        };
        // What is drawn with neither text nor fill has no colour to compare. A box
        // has its mark in a colour of its own.
        const parts = [];
        for (const control of document.querySelectorAll(selector))
          if (control.checkVisibility() && !control.closest("[inert]"))
            for (const el of [control, ...control.querySelectorAll("*:not(input, path, use, g)")])
              if (el.closest(selector) === control) parts.push(el);
        window.looks ??= {};
        window.looks[at] = new Map(
          parts.map((el) => {
            const { color, backgroundColor } = getComputedStyle(el);
            return [el, [pixel(color), pixel(backgroundColor)]];
          }),
        );
        if (at !== "end") return;
        const { start, middle, end } = window.looks;
        delete window.looks;
        const way = (el, i) => {
          const [a, b, c] = [start, middle, end].map((look) => look.get(el)?.[i]);
          const long = a && b && c && a.reduce((sum, v, j) => sum + (c[j] - v) ** 2, 0);
          if (long > 200) return a.reduce((sum, v, j) => sum + (b[j] - v) * (c[j] - v), 0) / long;
        };
        const apart = [];
        const compared = [];
        for (const el of end.keys()) {
          let behind = el.closest(selector);
          while (behind && way(behind, 1) === undefined) behind = behind.parentElement;
          if (!behind) continue;
          for (const i of [0, 1]) {
            const own = way(el, i);
            if (own === undefined || (i && el === behind)) continue;
            const name = `${el.closest(selector).className} > ${el.localName}.${el.getAttribute("class")}`;
            compared.push(name);
            const fill = way(behind, 1);
            if (Math.abs(own - fill) > 0.15)
              apart.push(`${name} ${own.toFixed(2)}, not ${fill.toFixed(2)}`);
          }
        }
        return { apart, compared };
      },
      [selector, at],
    );
  const found = { apart: new Set(), compared: new Set() };
  // The page has no motion here, and only the colours ease with "Reduced".
  const motion = await page.evaluate(() => {
    const { dataset } = document.documentElement;
    const before = dataset.motion;
    dataset.motion = "Reduced";
    return before;
  });
  await cdp.send("Animation.enable");
  await cdp.send("Animation.setPlaybackRate", { playbackRate: 0.0001 });
  for (const state of [["hover"], ["hover", "active"], []]) {
    await look("start");
    await force(state);
    await look("middle");
    const { apart, compared } = await look("end");
    for (const name of apart) found.apart.add(`${state.at(-1) ?? "at rest"} ${name}`);
    for (const name of compared) found.compared.add(name);
  }
  await cdp.send("Animation.setPlaybackRate", { playbackRate: 1 });
  await page.evaluate((motion) => {
    const { dataset } = document.documentElement;
    if (motion) dataset.motion = motion;
    else delete dataset.motion;
  }, motion);
  return { apart: [...found.apart], compared: found.compared.size };
}

// Lists the text of controls that is hard to read in one of these states, and what
// loses its colour there: text most of it, and what is no text any.
async function faint(page, cdp, settled, states) {
  // A late answer can draw the lists again.
  await settled();
  const { root } = await cdp.send("DOM.getDocument", { depth: 0 });
  const selector = "button, select, summary, .pressable";
  const { nodeIds } = await cdp.send("DOM.querySelectorAll", { nodeId: root.nodeId, selector });
  const found = [];
  const force = async (forcedPseudoClasses) => {
    for (const nodeId of nodeIds)
      await cdp.send("CSS.forcePseudoState", { nodeId, forcedPseudoClasses }).catch((e) => {
        // A notice can have gone by itself.
        if (!/Could not find node/.test(e.message)) throw e;
      });
  };
  for (const state of states) {
    await force(state);
    const texts = await page.evaluate(
      ([selector, rest]) => {
        const paint = new OffscreenCanvas(1, 1).getContext("2d", { willReadFrequently: true });
        const luminance = (colors) => {
          for (const color of colors) {
            paint.fillStyle = color;
            paint.fillRect(0, 0, 1, 1);
          }
          const [r, g, b] = [...paint.getImageData(0, 0, 1, 1).data].map((v) =>
            v <= 10 ? v / 3294.6 : ((v / 255 + 0.055) / 1.055) ** 2.4,
          );
          return 0.2126 * r + 0.7152 * g + 0.0722 * b;
        };
        const texts = [];
        // At rest too, a row must not change the colour of its flag.
        const page = getComputedStyle(document.documentElement);
        const pixel = (color) => {
          luminance([color]);
          return `${paint.getImageData(0, 0, 1, 1).data}`;
        };
        for (const [sign, name, paints] of [
          [".reviewFlag[aria-pressed=true] svg", "--red", "stroke"],
          [".panelButton", "--strong", "color"],
        ])
          for (const el of document.querySelectorAll(sign)) {
            const now = pixel(getComputedStyle(el)[paints]);
            const colour = pixel(page.getPropertyValue(name));
            if (el.checkVisibility() && now !== colour)
              texts.push(`${sign} is ${now}, not ${colour}`);
          }
        for (const el of document.querySelectorAll(selector))
          for (const at of [el, ...el.querySelectorAll("*")]) {
            const own = [...at.childNodes].some((n) => n.nodeType === 3 && n.data.trim());
            if (!own || !at.checkVisibility() || at.closest("[inert], :disabled")) continue;
            const layers = [];
            for (let up = at; up; up = up.parentElement)
              layers.unshift(getComputedStyle(up).backgroundColor);
            const [a, b] = [luminance(layers), luminance([...layers, getComputedStyle(at).color])];
            paint.clearRect(0, 0, 1, 1);
            luminance([getComputedStyle(at).color]);
            const parts = [...paint.getImageData(0, 0, 1, 1).data].slice(0, 3);
            const most = Math.max(...parts);
            const colour = (most - Math.min(...parts)) / (most || 1);
            if (rest) at.colour = colour;
            else if (at.colour > 0.3 && colour < 0.4 * at.colour)
              texts.push(`${at.textContent.trim().slice(0, 20)} from ${at.colour} to ${colour}`);
            const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
            if (ratio < 4.5)
              texts.push(`${at.textContent.trim().slice(0, 20)} ${ratio.toFixed(2)}`);
          }
        return texts;
      },
      [selector, !state.length],
    );
    found.push(...texts.map((text) => `${state.at(-1) ?? "at rest"} ${text}`));
  }
  await force([]);
  return found;
}

// Every control changes under the pointer and while it is pressed.
async function controls(page, settled) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("DOM.enable");
  await cdp.send("CSS.enable");
  const check = async (window, least, ...expected) => {
    await page.mouse.move(600, 8);
    // A late answer can draw controls again while they are compared.
    await settled();
    const { count, same, found } = await plain(page, cdp);
    for (const row of expected) assert.ok(found.has(row), `${window} has no ${row}`);
    assert.ok(count >= least, `${window} has ${count} controls`);
    assert.deepEqual(
      same,
      [],
      `${window} has controls without a hover or pressed colour, or a hand`,
    );
    const { apart, compared } = await uneven(page, cdp);
    assert.ok(compared >= least, `${window} has ${compared} coloured parts`);
    assert.deepEqual(apart, [], `${window} has parts that change apart from their control`);
  };
  const readable = async () => {
    await changeAndRead(page, { "viewer.color_scheme": schemes[1][0] });
    for (const [theme, light] of schemes) {
      await page.evaluate((theme) => (document.documentElement.dataset.theme = theme), theme);
      // In the dark schemes only text that is pressed can be fainter.
      const states = [[], ["hover"], ...(light ? [["hover", "active"]] : [])];
      assert.deepEqual(await faint(page, cdp, settled, states), [], theme);
    }
    await changeAndRead(page, { "viewer.color_scheme": schemes[0][0] });
  };
  await page.locator(".cap .filter").click();
  await page.getByLabel("Include", { exact: true }).waitFor();
  await check("The reader", 30, ".item", ".rangeRow");
  await readable();
  // Its notice would go by itself while the controls are looked at.
  const notice = page.locator(".messages > div").filter({ hasText: "Color scheme" });
  await notice.getByLabel("Dismiss").click();
  await notice.waitFor({ state: "detached" });
  await page.locator(".cap .filter").click();
  await page.getByRole("button", { name: "Compare with" }).click();
  await page.locator(".choices button").filter({ hasText: "main" }).waitFor();
  await check("The commit picker", 30);
  await page.keyboard.press("Escape");
  await page.locator(".summaryToggle").click();
  await page.locator(".summary").waitFor();
  await check("The summary", 30);
  await page.keyboard.press("Escape");
  await page.locator(".code").press("c");
  await page.locator(".blurb").waitFor();
  await check("The comment box", 30);
  await page.keyboard.press("Escape");
  await gear(page).click();
  await settings(page).locator(".setting").first().waitFor();
  await check("Settings", 20);
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Launcher" }).click();
  await page.locator(".launcher .entry").first().waitFor();
  await check("The launcher", 8, ".entry", ".repository");
  const flag = page.locator(".entry.current .reviewFlag");
  await flag.click();
  await flag.and(page.locator("[aria-pressed=true]")).waitFor();
  await readable();
  await flag.click();
  await flag.and(page.locator("[aria-pressed=false]")).waitFor();
  await page.keyboard.press("Escape");
  await cdp.detach();
}

// With the animations held at their first frame, what the page does at once and
// what only follows can be told apart.
async function movement(page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Animation.enable");
  const hold = (held) => cdp.send("Animation.setPlaybackRate", { playbackRate: held ? 0.0001 : 1 });
  const moving = (selector) =>
    page.evaluate(
      (selector) =>
        document
          .getAnimations()
          .filter(({ effect }) => effect.target.closest(selector))
          .map((a) => a.transitionProperty ?? a.animationName),
      selector,
    );
  const still = () => page.waitForFunction(() => !document.getAnimations().length);
  const level = (value) =>
    page.waitForFunction((value) => document.documentElement.dataset.motion === value, value);
  const dialog = settings(page);
  const panel = page.locator(".panelButton");

  await motion(page, "Full");
  await page.reload();
  await page.locator(".source").first().waitFor();
  assert.deepEqual(await moving("*"), [], "a page that opens is simply there");
  await page.mouse.move(400, 400);
  await level("Full");

  // A picker shows the colour in use, not one that a control eases from.
  await gear(page).click();
  const search = dialog.getByRole("searchbox");
  await search.fill("comparisons");
  assert.equal(await dialog.getByLabel("Pick Added lines").inputValue(), "#8ad18d");
  await search.fill("");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  await still();

  // Resizing the window does not slide the panel.
  const size = await page.evaluate(() => ({ width: innerWidth, height: innerHeight }));
  const aside = page.locator("aside");
  await hold(true);
  await page.setViewportSize({ ...size, width: 600 });
  await aside.waitFor({ state: "hidden" });
  assert.ok(!(await moving("aside")).includes("translate"));
  await page.setViewportSize(size);
  await aside.waitFor();
  assert.ok(!(await moving("aside")).includes("translate"));
  await hold(false);
  await still();

  // The code takes its new place at once. Only the panel and its icon slide.
  const left = () => page.locator("main").evaluate((el) => el.getBoundingClientRect().left);
  const open = await left();
  assert.ok(open > 100);
  await hold(true);
  await panel.click();
  assert.equal(await left(), 7);
  assert.ok((await moving("aside")).includes("translate"));
  assert.ok((await moving(".shade")).includes("transform"));
  assert.deepEqual(await moving("main"), []);
  const inert = (els) => els.map((el) => el.inert);
  assert.deepEqual(await page.locator("aside, .scrim").evaluateAll(inert), [true, true]);
  await panel.click();
  assert.equal(await left(), open);
  await hold(false);
  await still();

  // A folder's rows arrive when it opens, not when they are scrolled to. Rows
  // that the pointer has left do not keep fading.
  const folder = page.locator('.tree [data-path="src"]');
  await folder.click();
  await folder.and(page.locator('[aria-expanded="false"]')).waitFor();
  await still();
  await hold(true);
  await folder.click();
  await page.locator('.tree [data-path="src/loaf1.txt"]').waitFor();
  assert.ok((await moving(".tree")).includes("arrive"));
  await hold(false);
  await still();
  await hold(true);
  await page.locator(".tree").evaluate((el) => el.scrollTo(0, el.scrollHeight));
  await page.locator('.tree [data-path="src/loaf9.txt"]').waitFor();
  assert.ok(!(await moving(".tree")).includes("arrive"));
  await hold(false);
  const rows = page.locator(".tree .file:not(.current)");
  await rows.nth(-4).hover();
  await still();
  await hold(true);
  await rows.nth(-3).hover();
  const fading = () => document.getAnimations().map(({ effect }) => effect.target.dataset.path);
  assert.deepEqual(
    [...new Set(await page.evaluate(fading))],
    [await rows.nth(-3).getAttribute("data-path")],
  );
  await hold(false);

  // A stylesheet shows at once, everywhere, and its rules win over the shared ones.
  const restyle = async (css, text) => {
    change(page, "viewer.stylesheet", css);
    await page.waitForFunction(
      (text) => getComputedStyle(document.documentElement).getPropertyValue("--ink") === text,
      text,
    );
  };
  const ink = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue("--ink"),
  );
  await gear(page).click();
  await dialog.waitFor();
  await still();
  await hold(true);
  await restyle(
    `:root { --ink: red; --edge: red; --strong: red; --muted: red; --panel: #123456; }
    button { background: #010203; padding: 7px; transition: scale 3s; }`,
    "red",
  );
  assert.deepEqual(await moving("header, .workspace, dialog"), []);
  const style = await gear(page).evaluate((el) => {
    const { backgroundColor, padding, transitionProperty } = getComputedStyle(el);
    return [backgroundColor, padding, transitionProperty];
  });
  assert.deepEqual(style, ["rgb(1, 2, 3)", "7px", "scale"]);
  // A row in the tree has the padding too, and keeps its level.
  await page.locator(".tree").evaluate((el) => el.scrollTo(0, 0));
  const row = page.locator('.tree .file[aria-level="2"]').first();
  const [padding, level2] = await row.evaluate((el) => [
    getComputedStyle(el).padding,
    el.querySelector(".treeIcon").getBoundingClientRect().left - el.getBoundingClientRect().left,
  ]);
  assert.equal(padding, "7px");
  assert.ok(level2 > 25, `the icon starts at ${level2} px`);
  await hold(false);

  // An endless animation of the person's own does not keep a closed window.
  await restyle(
    `:root { --ink: blue; --ease: 300ms; --move: 300ms; } @keyframes pulse { to { opacity: 0.8; } }
    [data-area="settings"], [data-area="top-bar"] { animation: pulse 1s infinite; }`,
    "blue",
  );
  await page.keyboard.press("Escape");
  await page.locator("dialog.leaving").waitFor({ state: "detached" });

  // None ends what is on its way, and the stylesheet's durations with it.
  await hold(true);
  await panel.click();
  assert.ok((await moving("aside")).includes("translate"));
  await motion(page);
  await level("None");
  assert.deepEqual([...new Set(await moving("*"))], ["pulse"]);
  assert.equal(await page.evaluate(() => localStorage.getItem("rvw.motion")), "None");
  await panel.click();
  assert.deepEqual([...new Set(await moving("*"))], ["pulse"]);
  await panel.click();
  // The person's own animation goes on when the settings are read again.
  await restyle(
    `:root { --ink: green; } @keyframes rise { to { opacity: 0.8; } }
    [data-area="top-bar"] { animation: rise 20s; }`,
    "green",
  );
  assert.deepEqual(await moving("*"), ["rise"]);
  await hold(false);
  await restyle("", ink);
  await motion(page, "Full");
  await level("Full");
  await panel.click();
  await still();

  // A window on its way out takes neither keys nor clicks.
  await page.locator(".source").first().click();
  await gear(page).click();
  await dialog.waitFor();
  const describing = (window) =>
    window
      .locator(".about > div")
      .nth(1)
      .evaluate((el) => {
        const { color, fontSize } = getComputedStyle(el);
        return [color, fontSize];
      });
  const described = await describing(dialog);
  await still();
  await hold(true);
  await page.keyboard.press("Escape");
  await page.locator("dialog.leaving").waitFor();
  assert.deepEqual(await describing(page.locator("dialog.leaving")), described);
  assert.equal(await page.locator("dialog[open]").count(), 0);
  // Opened again at once, the window is the only one with its name and ids.
  await gear(page).click();
  await search.fill("comparisons");
  await dialog.getByLabel("Pick Added lines").waitFor();
  assert.equal(await page.locator("dialog").count(), 2);
  const repeated = await page.evaluate(() => {
    const ids = [...document.querySelectorAll('[id]:not([id=""])')].map((el) => el.id);
    return ids.filter((id, i) => ids.indexOf(id) !== i);
  });
  assert.deepEqual(repeated, []);
  await search.fill("");
  await page.keyboard.press("Escape");
  await page.locator("dialog[open]").waitFor({ state: "detached" });
  await page.keyboard.press("c");
  await page.locator(".blurb textarea").fill("Rise");
  await page.keyboard.press(process.platform === "darwin" ? "Meta+Enter" : "Control+Enter");
  await page.locator(".blurb:not([inert])").waitFor({ state: "detached" });
  await page.locator(".blurb.leaving").waitFor();
  await page.locator(".code .marker").hover();
  await page.locator(".markPreview").waitFor();
  // The card at a name turns into its list without fading in again.
  await point(page, "const loaf = rye", "rye");
  await page.locator(".signature").waitFor();
  await page.keyboard.press("w");
  await page.locator(".navigationResults .results button").first().waitFor();
  assert.ok(!(await moving(".navigationResults")).includes("appear"));
  await page.keyboard.press("Escape");
  await page.locator(".summaryToggle").click();
  await page.locator(".summary").waitFor();
  await page.locator(".summary .cap button").click();
  await page.locator(".summary:not([inert])").waitFor({ state: "detached" });
  await hold(false);
  await page.locator(".leaving").first().waitFor({ state: "detached" });

  // Reduced ends a slide on its way, and keeps the fades.
  await hold(true);
  await panel.click();
  assert.ok((await moving("aside")).includes("translate"));
  await motion(page, "Reduced");
  await level("Reduced");
  const going = await moving("aside, .shade");
  assert.ok(going.includes("opacity"));
  assert.ok(!going.includes("translate") && !going.includes("transform"), `${going}`);
  await panel.click();
  await hold(false);
  await still();
  await hold(true);
  await panel.click();
  assert.deepEqual(await moving("aside, .shade"), ["opacity"]);
  await gear(page).click();
  assert.ok((await moving("dialog")).includes("arrive"));
  assert.equal(
    await dialog.locator(".contents").evaluate((el) => getComputedStyle(el).translate),
    "0px",
  );
  await hold(false);
  await page.keyboard.press("Escape");
  await panel.click();

  await motion(page);
  await level("None");
  await still();
  await hold(true);
  await panel.click();
  await panel.click();
  await gear(page).click();
  await dialog.waitFor();
  const leaving = await dialog.locator(".cap button").evaluate(async (button) => {
    button.click();
    await undefined;
    return document.querySelectorAll(".leaving").length;
  });
  assert.equal(leaving, 0);
  assert.deepEqual(await moving("*"), []);
  await hold(false);
  await cdp.detach();
}

export async function controlsAndMotion(page, root, env, rvw) {
  const { url, withdraw } = review(root, env, rvw);
  const settled = settles(page, "/owner/");
  await page.goto(url);
  await page.locator(".source").first().waitFor();
  await controls(page, settled);
  await movement(page);
  // Later checks count the reviews in the launcher.
  withdraw();
}
