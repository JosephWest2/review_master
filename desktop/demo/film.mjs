// Records a page as a film, one frame at a time. The clock of the page only moves from one
// frame to the next, so a slow machine takes longer and records the same. The story is in
// story.mjs.
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { setTimeout } from "node:timers/promises";
import { chromium } from "playwright-core";
import { flags } from "../installation.mjs";
import { animate } from "./webp.mjs";

const fps = 30;
// The window as the page sees it, and where it stands in the picture.
const view = { width: 1200, height: 700 };
const picture = { width: 1920, height: 1200 };
const screen = { x: 90, y: 46, width: 1740, height: 1015 };
const start = new Date("2026-06-03T09:41:00Z");

// What is missing on this machine, in words.
export function needs() {
  let encoders = "";
  try {
    encoders = execFileSync("ffmpeg", ["-hide_banner", "-encoders"], { encoding: "utf8" });
  } catch {}
  if (!encoders.includes("libx264"))
    return 'make demo needs ffmpeg with libx264: "apt install ffmpeg" or "brew install ffmpeg".';
}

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
    args: [
      ...flags,
      "--force-color-profile=srgb",
      "--font-render-hinting=none",
      "--disable-lcd-text",
      "--disable-smooth-scrolling",
      "--disable-gpu",
    ],
  });
  const context = await browser.newContext({
    viewport: view,
    locale: "en-US",
    timezoneId: "UTC",
  });
  await context.clock.install({ time: start });
  await context.clock.pauseAt(start);
  // Keys look the same wherever it is made. The daemon has a real clock, so its times are
  // turned into those of the film: all are the start, and an answer is due 15 seconds after
  // the page first hears of it.
  await context.addInitScript((start) => {
    Object.defineProperty(navigator, "platform", { get: () => "Linux x86_64" });
    const show = Date.prototype.toLocaleString;
    Date.prototype.toLocaleString = (...how) => show.apply(new Date(start), how);
    const due = new Map();
    Response.prototype.json = async function () {
      return JSON.parse(await this.text(), (key, value) => {
        if (key !== "due" || !value) return value;
        if (!due.has(value)) due.set(value, Date.now() + 15_000);
        return due.get(value);
      });
    };
  }, start.getTime());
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
  // A turn of the page's real loop. Its timers stand still.
  const turn = () =>
    page.evaluate(
      () =>
        new Promise((done) => {
          const { port1, port2 } = new MessageChannel();
          port1.onmessage = () => done();
          port2.postMessage(0);
        }),
    );
  // Every answer is there before the next frame, so it always comes in the same one.
  async function answered() {
    for (let quiet = 0; quiet < 2; quiet = open.size ? 0 : quiet + 1) {
      await turn();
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

  const film = { page, clips: [], stills: new Map() };
  const frames = join(env.HOME, "frames");
  mkdirSync(frames);
  const cdp = await context.newCDPSession(page);
  // Each picture with the number of frames that show it.
  const shots = [];
  let time = 0;
  let shown = "";
  const pointer = { x: 760, y: 420, down: 0 };
  const camera = { x: 0, y: 0, width: view.width };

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
      hand.innerHTML = `<svg width="28" height="28" viewBox="0 0 28 28"><path fill="#fff"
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
    const dirty = await draw(pointer);
    time++;
    if (rehearse) return;
    const now = JSON.stringify([pointer, camera]);
    if (dirty || now !== shown || !shots.length) {
      const scale = screen.width / camera.width;
      const height = screen.height / scale;
      const { data } = await cdp.send("Page.captureScreenshot", {
        format: "png",
        optimizeForSpeed: true,
        clip: { x: camera.x, y: camera.y, width: camera.width, height, scale },
      });
      const path = join(frames, `${shots.length}.png`);
      writeFileSync(path, data, "base64");
      shots.push({ path, frames: 0 });
      shown = now;
    }
    shots.at(-1).frames++;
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

  Object.assign(film, {
    prepare,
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
    // A character per frame reads as fast, even typing.
    async type(text) {
      for (const char of text) {
        await page.keyboard.type(char);
        await frame();
      }
    },
    // Moves close to a part of the window, or back to all of it.
    async look(target, zoom = 1, ms = 900) {
      const from = { ...camera };
      const to = { x: 0, y: 0, width: view.width / zoom };
      if (target) {
        const height = view.height / zoom;
        const at = await box(target);
        const near = (v, room) => Math.min(Math.max(v, 0), room);
        to.x = near(at.x + at.width / 2 - to.width / 2, view.width - to.width);
        to.y = near(at.y + at.height / 2 - height / 2, view.height - height);
      }
      await over(ms, (t) => {
        for (const key of ["x", "y", "width"]) camera[key] = between(from[key], to[key], t);
      });
    },
    // Text under the window, until the next one.
    say: (text) => film.clips.push({ text, from: time }),
    // A card over the whole picture.
    async card(html, ms) {
      film.clips.push({ card: html, from: time });
      await film.hold(ms);
      film.clips.push({ from: time });
    },
    // A picture of the whole window, without the pointer.
    async still(name) {
      if (rehearse) return;
      const hand = page.locator("#film");
      await hand.evaluate((el) => el.hidePopover());
      const path = join(frames, `${name}.png`);
      const { data } = await cdp.send("Page.captureScreenshot", {
        format: "png",
        clip: { x: 0, y: 0, ...view, scale: 1.5 },
      });
      writeFileSync(path, data, "base64");
      await hand.evaluate((el) => el.showPopover());
      film.stills.set(name, path);
    },
    async close() {
      clearInterval(alive);
      await browser.close();
    },
    // What went wrong in the page while nobody looked.
    check() {
      if (failed.length) throw Error(`The page had an error: ${failed[0]}`);
    },
    write: (out) => write(context, { ...film, shots, length: time, dir: frames }, out),
  });
  return film;
}

// Cuts a stream into pictures of one size.
async function* pictures(stream, size) {
  let picture = Buffer.alloc(size);
  let filled = 0;
  for await (let data of stream)
    while (data.length) {
      const part = data.subarray(0, size - filled);
      part.copy(picture, filled);
      filled += part.length;
      data = data.subarray(part.length);
      if (filled < size) continue;
      yield picture;
      picture = Buffer.alloc(size);
      filled = 0;
    }
}

async function toWebp([data, quality]) {
  const image = await createImageBitmap(
    await (await fetch(`data:image/png;base64,${data}`)).blob(),
  );
  const canvas = new OffscreenCanvas(image.width, image.height);
  canvas.getContext("2d").drawImage(image, 0, 0);
  const blob = await canvas.convertToBlob({ type: "image/webp", quality });
  const bytes = new Uint8Array(await blob.arrayBuffer());
  return btoa(Array.from(bytes, (byte) => String.fromCharCode(byte)).join(""));
}

const inter = readFileSync(new URL("../../client/src/fonts/inter.woff2", import.meta.url));
const style = `
  @font-face { font-family: Inter; font-weight: 400 750;
    src: url(data:font/woff2;base64,${inter.toString("base64")}) format("woff2"); }
  * { margin: 0; box-sizing: border-box; }
  body { font: 500 46px/1.2 Inter; color: #e8edf5; letter-spacing: -0.012em; }
  .say { width: ${picture.width}px; height: 139px; display: grid; place-content: center;
    text-align: center; }
  kbd { font: 600 38px/1 Inter; padding: 4px 16px 7px; margin: 0 4px; border-radius: 10px;
    background: #2b3a50; border: 2px solid #4a5f7d; border-bottom-width: 5px; }
  .back { width: ${picture.width}px; height: ${picture.height}px;
    background: radial-gradient(120% 90% at 50% 0, #1d3557, #101826 62%, #0b111b); }
  .card { display: grid; place-content: center; justify-items: center; text-align: center;
    gap: 34px; }
  .card h1 { font-size: 104px; font-weight: 700; letter-spacing: -0.035em; line-height: 1.06; }
  .card p { font-size: 50px; color: #a9b8cd; font-weight: 450; }
  .card small { font-size: 38px; color: #6fb3ff; letter-spacing: 0; }
  .hole { position: absolute; left: ${screen.x}px; top: ${screen.y}px;
    width: ${screen.width}px; height: ${screen.height}px; border-radius: 18px; }
`;

// Puts the pictures in their window, with the captions, and writes the files.
async function write(context, { clips, stills, shots, length, dir }, out) {
  const page = await context.newPage();
  await page.setViewportSize(picture);
  const draw = async (name, html, height) => {
    await page.setContent(`<style>${style}</style>${html}`);
    await page.evaluate(() => document.fonts.ready);
    const path = join(dir, name);
    await page.screenshot({
      path,
      omitBackground: true,
      clip: { x: 0, y: 0, width: picture.width, height },
    });
    return path;
  };
  // The background with a hole for the window, whose corners are round.
  const { x, y, width, height } = screen;
  const [w, h, r] = [picture.width, picture.height, 18];
  const hole = `M0 0H${w}V${h}H0ZM${x + r} ${y}a${r} ${r} 0 0 0 ${-r} ${r}v${height - 2 * r}a${r} ${r} 0 0 0 ${r} ${r}h${width - 2 * r}a${r} ${r} 0 0 0 ${r} ${-r}v${2 * r - height}a${r} ${r} 0 0 0 ${-r} ${-r}z`;
  const inputs = [
    await draw(
      "frame.png",
      `<div class="back" style="clip-path: path(evenodd, '${hole}')"></div>
      <div class="hole" style="box-shadow: inset 0 0 0 2px #ffffff26"></div>`,
      picture.height,
    ),
  ];
  const fade = 0.25;
  const steps = [
    `color=black:s=${w}x${h}:r=${fps}[black]`,
    `[black][0:v]overlay=${x}:${y}:shortest=1[a0]`,
    `[1:v]loop=-1:1,setpts=N/${fps}/TB[f]`,
    `[a0][f]overlay=shortest=1[b0]`,
  ];
  let last = "b0";
  for (const [i, { text, card, from }] of clips.entries()) {
    if (!text && !card) continue;
    const until = clips[i + 1]?.from ?? length;
    const path = await draw(
      `clip${i}.png`,
      card ? `<div class="back card">${card}</div>` : `<div class="say"><p>${text}</p></div>`,
      card ? h : 139,
    );
    inputs.push(path);
    const n = inputs.length;
    const [a, b] = [from / fps, until / fps];
    // The film begins on a card and ends on one, so those edges are hard.
    const come = from ? `,fade=in:st=${a}:d=${fade}:alpha=1` : "";
    const go = until < length ? `,fade=out:st=${b - fade}:d=${fade}:alpha=1` : "";
    steps.push(
      `[${n}:v]loop=-1:1,setpts=N/${fps}/TB,format=rgba${come}${go}[c${n}]`,
      `[${last}][c${n}]overlay=0:${card ? 0 : y + height}:shortest=1:enable='between(t,${a},${b})'[v${n}]`,
    );
    last = `v${n}`;
  }
  const small = { width: out.readme.width, height: 2 * Math.round((out.readme.width * h) / w / 2) };
  steps.push(
    `[${last}]split[full][small]`,
    `[full]format=yuv420p[film]`,
    `[small]fps=${out.readme.fps},scale=${small.width}:${small.height}:flags=lanczos[readme]`,
  );
  const args = [
    ...["-y", "-v", "error", "-f", "image2pipe", "-c:v", "png", "-framerate", String(fps)],
    ...["-i", "-", ...inputs.flatMap((path) => ["-i", path])],
    ...["-filter_complex", steps.join(";")],
    ...["-map", "[film]", "-c:v", "libx264", "-preset", "medium", "-crf", "23"],
    ...["-movflags", "+faststart", "-map_metadata", "-1", join(dir, "film.mp4")],
    ...["-map", "[readme]", "-f", "rawvideo", "-pix_fmt", "rgba", "-"],
  ];
  const ffmpeg = spawn("ffmpeg", args, { stdio: ["pipe", "pipe", "inherit"] });
  const done = once(ffmpeg, "close");
  // It says itself why it ended.
  ffmpeg.stdin.on("error", () => {});
  async function give() {
    for (const { path, frames } of shots) {
      const data = readFileSync(path);
      for (let i = 0; i < frames; i++)
        if (!ffmpeg.stdin.write(data)) await Promise.race([once(ffmpeg.stdin, "drain"), done]);
    }
    ffmpeg.stdin.end();
  }
  const [film] = await Promise.all([
    animate(page, pictures(ffmpeg.stdout, small.width * small.height * 4), {
      ...small,
      ...out.readme,
    }),
    give(),
  ]);
  const [code] = await done;
  if (code) throw Error("ffmpeg could not write the film.");
  writeFileSync(join(dir, "film.webp"), film);
  for (const [name, path] of stills) {
    const data = readFileSync(path).toString("base64");
    const image = await page.evaluate(toWebp, [data, 0.85]);
    writeFileSync(join(dir, `${name}.webp`), image, "base64");
  }
  await page.close();
  // All of them, or none.
  for (const path of [out.film, out.readme.path]) mkdirSync(dirname(path), { recursive: true });
  copyFileSync(join(dir, "film.mp4"), out.film);
  copyFileSync(join(dir, "film.webp"), out.readme.path);
  for (const name of stills.keys())
    copyFileSync(join(dir, `${name}.webp`), join(dirname(out.readme.path), `${name}.webp`));
}
