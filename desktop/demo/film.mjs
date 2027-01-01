// Records a page as a film, one frame at a time. The clock of the page only moves from one
// frame to the next, so a slow machine takes longer and records the same.
import { setTimeout } from "node:timers/promises";
import { chromium } from "playwright-core";
import { flags } from "../installation.mjs";
import { nameBox } from "../navigation.mjs";
import { animation } from "./webp.mjs";

// The README shows it about 830 pixels wide, and letters have to be read there.
const view = { width: 960, height: 640 };
const picture = { ...view, bar: 32, scale: 2, fps: 20 };
const { fps } = picture;
const start = new Date("2026-06-03T09:41:00Z");

// As a hand moves: slow to start, slow to stop.
const ease = (t) => t * t * t * (t * (6 * t - 15) + 10);
const between = (a, b, t) => a + (b - a) * t;

// A rehearsal goes through everything and takes no pictures.
export async function openFilm(env, { rehearse } = {}) {
  const browser = await chromium.launch({
    channel: "chrome",
    // Chrome has no sandbox for root. The pages are this project's own.
    chromiumSandbox: process.getuid?.() !== 0,
    env,
    // make.mjs ends everything itself.
    handleSIGINT: false,
    handleSIGTERM: false,
    handleSIGHUP: false,
    args: [
      ...flags,
      "--force-color-profile=srgb",
      "--font-render-hinting=none",
      "--disable-lcd-text",
      "--disable-smooth-scrolling",
      "--disable-gpu",
      // Looks up no name, so it needs no network.
      "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
    ],
  });
  const context = await browser.newContext({
    viewport: view,
    locale: "en-US",
    timezoneId: "UTC",
  });
  await context.clock.install({ time: start });
  await context.clock.pauseAt(start);
  // Keys look the same wherever it is made. The daemon has a real clock, so an answer
  // is due 15 seconds after the page first hears of it.
  await context.addInitScript(() => {
    Object.defineProperty(navigator, "platform", { get: () => "Linux x86_64" });
    // A move to the same place is none. See frame().
    for (const type of ["pointermove", "mousemove"]) {
      let last;
      const still = (event) => {
        const at = `${event.clientX} ${event.clientY}`;
        if (at === last) event.stopImmediatePropagation();
        last = at;
      };
      window.addEventListener(type, still, true);
    }
    // The page paints before it reads the end of a long answer. Its clock waits for the whole
    // answer, so it gets it at once.
    const ask = window.fetch;
    window.fetch = async (...all) => {
      const answer = await ask(...all);
      const body = await answer.arrayBuffer();
      return new Response(body.byteLength ? body : null, answer);
    };
    const due = new Map();
    Response.prototype.json = async function () {
      return JSON.parse(await this.text(), (key, value) => {
        if (key !== "due" || !value) return value;
        if (!due.has(value)) due.set(value, Date.now() + 15_000);
        return due.get(value);
      });
    };
  });
  const page = await context.newPage();
  page.setDefaultTimeout(10_000);
  const failed = [];
  page.on("pageerror", (error) => failed.push(error.message));

  // Requests on their way. One is always open, which waits for news from the daemon. It is
  // held here and answered only with news, so that it never comes in the middle of a frame.
  const open = new Set();
  let news;
  await page.route("**/owner/events", (route) => {
    news = route;
  });
  page.on("request", (r) => r.url().endsWith("/owner/events") || open.add(r));
  for (const end of ["requestfinished", "requestfailed"]) page.on(end, (r) => open.delete(r));
  // A page that hangs would stop all of this for good, as most calls to it have no limit.
  const hung = Promise.withResolvers();
  hung.promise.catch(() => {});
  let turned = Date.now();
  const watch = setInterval(() => {
    if (Date.now() - turned > 30_000) hung.reject(Error("The page hangs."));
  }, 1000);
  // A turn of the page's real loop. Its timers stand still.
  const turn = async () => {
    await page.evaluate(
      () =>
        new Promise((done) => {
          const { port1, port2 } = new MessageChannel();
          port1.onmessage = () => done();
          port2.postMessage(0);
        }),
    );
    turned = Date.now();
  };
  // Every answer is there before the next frame, so it always comes in the same one.
  async function answered() {
    const end = Date.now() + 20_000;
    for (let quiet = 0; quiet < 2; quiet = open.size ? 0 : quiet + 1) {
      await turn();
      const [late] = open;
      if (late && Date.now() > end) throw Error(`No answer in 20 s: ${late.url()}`);
      if (open.size) await setTimeout(2);
    }
  }
  // Asks for news as the page would. The daemon answers at once if the page seems to have
  // missed something.
  async function ask(route) {
    const asked = route.request().postDataJSON();
    const response = await route.fetch({ postData: { ...asked, annotations: -1 } });
    const told = await response.json();
    const isNew =
      asked.version === undefined ||
      told.show ||
      told.events?.length ||
      ["version", "marks", "indexes", "listening", "annotations"].some(
        (key) => JSON.stringify(told[key]) !== JSON.stringify(asked[key]),
      );
    return isNew && { response };
  }
  async function heard() {
    await answered();
    for (let route = news; route; route = news !== route && news) {
      const found = await ask(route);
      if (!found) return;
      await route.fulfill(found);
      const end = Date.now() + 10_000;
      while (news === route) {
        if (Date.now() > end) throw Error("The page does not ask for news any more.");
        await turn();
      }
      await answered();
    }
  }
  // The daemon forgets a window that does not ask for a while. Taking a frame can be slow.
  const alive = setInterval(() => news && ask(news).catch(() => {}), 5000);

  const cdp = await context.newCDPSession(page);
  const pictures = await animation(await browser.newPage(), picture);
  let time = 0;
  let shown = "";
  let label = [];
  const pointer = { x: 620, y: 420, down: 0 };

  // Draws the pointer over everything, dialogs too, and sees whether anything changed.
  async function prepare() {
    await page.evaluate(() => {
      const sheet = new CSSStyleSheet();
      sheet.replaceSync(`
          * { caret-animation: manual; }
          #film { position: fixed; inset: 0 auto auto 0; margin: 0; padding: 0; border: 0;
            background: none; overflow: visible; pointer-events: none; width: 0; height: 0; }`);
      document.adoptedStyleSheets.push(sheet);
      const hand = document.createElement("div");
      hand.id = "film";
      hand.popover = "manual";
      hand.innerHTML = `<svg width="24" height="24" viewBox="0 0 28 28"><path fill="#fff"
          stroke="#111" stroke-width="1.6" stroke-linejoin="round"
          d="M3 2v19l5-4.6 3.3 7.6 3.6-1.6-3.3-7.4h7.2z"/></svg>`;
      document.body.append(hand);
      hand.showPopover();
      window.film = { hand, dirty: true, over: 0 };
      const changed = () => {
        window.film.dirty = true;
      };
      new MutationObserver((all) => {
        if (all.some(({ target }) => !hand.contains(target))) changed();
      }).observe(document, {
        subtree: true,
        childList: true,
        attributes: true,
        characterData: true,
      });
      for (const type of ["scroll", "input", "focusin", "focusout", "selectionchange"])
        document.addEventListener(type, changed, true);
      // The line under a name and the marks of a search change no element.
      for (const change of ["set", "delete", "clear"]) {
        const real = HighlightRegistry.prototype[change];
        HighlightRegistry.prototype[change] = function (...all) {
          changed();
          return real.apply(this, all);
        };
      }
    });
  }
  const draw = ({ x, y, down }) =>
    page.evaluate(
      ([x, y, down]) => {
        const { hand } = window.film;
        // A dialog or menu that opens lies above what was there before it.
        const over = [...document.querySelectorAll(":modal, :popover-open")];
        const top = over.filter((el) => el !== hand).length;
        if (top !== window.film.over) {
          hand.hidePopover();
          hand.showPopover();
          window.film.over = top;
        }
        hand.style.transform = `translate(${x - 3}px, ${y - 2}px) scale(${1 - 0.18 * down})`;
        const { dirty } = window.film;
        window.film.dirty = false;
        return dirty;
      },
      [x, y, down],
    );

  // One frame: the clock moves, every answer comes, and the picture is taken if it changed.
  async function frame() {
    const ms = Math.round(((time + 1) * 1000) / fps) - Math.round((time * 1000) / fps);
    await page.clock.runFor(ms);
    await answered();
    // Chrome notices at any time that something new is under a pointer at rest. This makes it
    // do so now, in the same frame of every film.
    await page.mouse.move(pointer.x, pointer.y);
    await answered();
    const dirty = await draw(pointer);
    time++;
    if (rehearse) return;
    const now = JSON.stringify([pointer, label]);
    if (!dirty && now === shown) return pictures.same();
    shown = now;
    const { data } = await cdp.send("Page.captureScreenshot", {
      format: "png",
      optimizeForSpeed: true,
      clip: { x: 0, y: 0, ...view, scale: picture.scale },
    });
    await pictures.add(data, label);
  }
  const count = (ms) => Math.max(1, Math.round((ms * fps) / 1000));
  async function over(ms, change) {
    const n = count(ms);
    for (let i = 1; i <= n; i++) {
      await change(ease(i / n));
      await frame();
    }
  }
  // A target is a locator, or a function that finds the box of something smaller.
  const box = async (target) => {
    if (target.waitFor) await target.waitFor();
    const found = await (target.boundingBox ? target.boundingBox() : target());
    if (!found) throw Error("It is not on screen.");
    return found;
  };

  const film = {
    page,
    // A name on the first line with a text.
    name: (text, name) => async () => {
      const { left, right, top, bottom } = await nameBox(
        page.locator("#source"),
        text,
        name,
        "head",
      );
      return { x: left, y: top, width: right - left, height: bottom - top };
    },
    prepare,
    // Fails when the page hangs.
    hung: hung.promise,
    seconds: () => time / fps,
    hold: (ms) => over(ms, () => {}),
    // Lets the page go on off camera, until something is there. Its clock moves in even
    // steps, each with all answers, so this takes it equally far every time.
    async until(target) {
      const end = Date.now() + 20_000;
      for (await heard(); !(await target.isVisible()); await heard()) {
        if (Date.now() > end) throw Error(`Waited 20 s for ${target}.`);
        await page.clock.runFor(20);
      }
    },
    // `at` is a part of the target, from its left upper corner.
    async move(target, ms = 700, at = { x: 0.5, y: 0.5 }) {
      const to = await box(target);
      const [x, y] = [to.x + to.width * at.x, to.y + to.height * at.y];
      const from = { ...pointer };
      const bend = Math.min(40, Math.hypot(x - from.x, y - from.y) / 8);
      await over(ms, async (t) => {
        pointer.x = between(from.x, x, t);
        pointer.y = between(from.y, y, t) - bend * Math.sin(Math.PI * t);
        await page.mouse.move(pointer.x, pointer.y);
      });
    },
    async click(target, ms, at) {
      await film.move(target, ms, at);
      await film.hold(120);
      await over(90, (t) => {
        pointer.down = t;
      });
      await page.mouse.down();
      await page.mouse.up();
      await over(120, (t) => {
        pointer.down = 1 - t;
      });
      await heard();
    },
    async press(key) {
      await page.keyboard.press(key);
      await frame();
      await heard();
    },
    // About 13 characters a second.
    async type(text) {
      for (const [i, char] of [...text].entries()) {
        await page.keyboard.type(char);
        for (let n = 0; n <= i % 2; n++) await frame();
      }
    },
    // The action and its key, in the line below the window.
    say(action, key) {
      label = [action, key];
    },
    async close() {
      clearInterval(alive);
      clearInterval(watch);
      await browser.close();
    },
    // What went wrong in the page while nobody looked.
    check() {
      if (failed.length) throw Error(`The page had an error: ${failed[0]}`);
    },
    file: pictures.file,
  };
  return film;
}
