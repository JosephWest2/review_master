import assert from "node:assert/strict";
import { execFile, execFileSync } from "node:child_process";
import { once } from "node:events";
import {
  appendFileSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  readlinkSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createServer as createPages } from "node:http";
import { connect, createServer } from "node:net";
import { join } from "node:path";
import { test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { promisify } from "node:util";
import { _electron, chromium } from "playwright-core";
import {
  checkedRanges,
  desktopOverlap,
  initialFeedback,
  layoutsWhileLoading,
  openingShow,
  pagesBroughtBack,
  previousRevisionPush,
  publishedDiscussions,
  rangeTicks,
  viewerActions,
  viewerComparison,
  viewerWindows,
} from "./actions.mjs";
import { closesWhatIsPointedAt } from "./active.mjs";
import { behaviourSettings } from "./behaviour.mjs";
import { exerciseClient, reviewSettings } from "./client.mjs";
import {
  awayDrafts,
  browserComments,
  desktopComment,
  feedbackList,
  fixture,
  openWhileTyping,
  whoHasIt,
  zoomComments,
} from "./comments.mjs";
import { diagrams } from "./diagrams.mjs";
import {
  exploration,
  filteredFiles,
  firstFile,
  indexAfterCommit,
  largeExplorer,
  lateColours,
} from "./exploration.mjs";
import { flags, installation, mac, motion } from "./installation.mjs";
import { controlsAndMotion } from "./motion.mjs";
import {
  bundledReferences,
  clickedNames,
  closingLetter,
  codeFixture,
  customProperties,
  followExploration,
  followNames,
  lateAnswers,
  listsAtTheName,
  mouseNames,
  pinnedLists,
  point,
  skippedNames,
  startupDocumentation,
  visibleDestinations,
} from "./navigation.mjs";
import { fileNotes, noteFromAnotherComparison, noteReview } from "./notes.mjs";
import { markdownPages } from "./pages.mjs";
import { resizePanes } from "./panes.mjs";
import { parts } from "./parts.mjs";
import { keepsThePlace } from "./place.mjs";
import { placementProbe } from "./probe-placement.mjs";
import { readReview } from "./reading.mjs";
import { news, setLayout } from "./responses.mjs";
import { attachedNavigation } from "./scip.mjs";
import { readingContext } from "./scroll.mjs";
import { secondPane } from "./second.mjs";
import { browserSelections } from "./selections.mjs";
import { shortcuts } from "./shortcuts.mjs";
import { ownStylesheet } from "./stylesheet.mjs";

// Keep one installation and paired session. Only a workflow boundary resets
// the watchdog. Playwright operations still have their own shorter deadlines.
const phaseLimit = 90_000;
const probing = process.env.RVW_PLACEMENT_PROBE;

// What a page answers after a failure, each question with a limit of its own. Without any
// answer a script hangs. Without a frame the browser does not draw it.
async function pageState(page, limit = 1000) {
  const state = {};
  const frame = () => new Promise((done) => requestAnimationFrame(() => done(true)));
  for (const [name, ask] of [
    ["answers", () => page.evaluate(() => true)],
    ["visibility", () => page.evaluate(() => document.visibilityState)],
    ["frame", () => page.evaluate(frame)],
    ["screenshot", () => page.screenshot().then(() => true)],
    ["frameAfter", () => page.evaluate(frame)],
  ]) {
    let timer;
    const late = new Promise((done) => {
      timer = setTimeout(done, limit, `no answer in ${limit} ms`);
    });
    state[name] = await Promise.race([ask().catch(() => "failed"), late]);
    clearTimeout(timer);
  }
  return state;
}

// `look` tells of the open pages once a phase has failed, before they are closed.
async function runPhases(report, run, look = () => {}) {
  const expired = Promise.withResolvers();
  let current, since, timer;
  let timeout;
  const record = (status) => {
    report(`${current} ${status} ${Math.round(performance.now() - since)} ms`);
  };
  function phase(name) {
    // Closing the browser during teardown can unblock an outstanding await.
    if (timeout) throw timeout;
    if (current) record("completed");
    current = name;
    since = performance.now();
    clearTimeout(timer);
    timer = setTimeout(() => {
      timeout = Error(`${name} timed out`);
      expired.reject(timeout);
    }, phaseLimit);
  }
  phase("installation");
  try {
    await Promise.race([run(phase), expired.promise]);
    record("completed");
  } catch (error) {
    record("failed");
    clearTimeout(timer);
    await look();
    throw error;
  } finally {
    clearTimeout(timer);
  }
}

test("a failed phase reports a page that hangs", async () => {
  const never = () => new Promise(() => {});
  const page = { evaluate: never, screenshot: () => Promise.reject(Error("Closed")) };
  const late = "no answer in 5 ms";
  assert.deepEqual(await pageState(page, 5), {
    answers: late,
    visibility: late,
    frame: late,
    screenshot: "failed",
    frameAfter: late,
  });
});

test("a stalled phase fails even after several long successful workflows", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const reports = [];
  const result = runPhases(
    (message) => reports.push(message),
    async (phase) => {
      for (const name of ["review", "exploration", "client", "stalled"]) {
        t.mock.timers.tick(phaseLimit - 1);
        phase(name);
      }
      await new Promise(() => {});
    },
  );
  t.mock.timers.tick(phaseLimit);
  await assert.rejects(result, /stalled timed out/);
  assert.equal(reports.length, 5);
  assert.match(reports.at(-1), /^stalled failed \d+ ms$/);
});

// The probe takes the place of the rest of the part it runs in.
const chosen = probing ? "1" : process.env.RVW_TEST_PART;
assert.ok(!chosen || parts[chosen], `There is no part ${chosen} of the desktop tests`);
for (const part of chosen ? [chosen] : Object.keys(parts))
  test(`installed Review Master, part ${part}`, async (t) => {
    const left = new Set(parts[part]);
    const pages = {};
    await runPhases(
      (message) => t.diagnostic(message),
      (phase) =>
        installed(t, part, pages, (name) => {
          phase(name);
          assert.ok(left.delete(name) || probing, `parts.mjs has no phase "${name}" to run here`);
        }),
      async () => {
        for (const [name, page] of Object.entries(pages))
          if (!page.isClosed())
            t.diagnostic(`The ${name} page ${JSON.stringify(await pageState(page))}`);
      },
    );
    if (!probing) assert.deepEqual([...left], [], "phases of this part that did not run");
  });

const buttonTitles = (page) =>
  page.evaluate(() =>
    [...document.querySelectorAll(".windowButtons")].map((group) =>
      [...group.children].map((button) => button.title),
    ),
  );

// The test display has no window manager, so record what the window is asked to do.
async function windowButtons(app, page, window) {
  assert.deepEqual(await buttonTitles(page), [[], ["Minimize", "Maximize", "Close window"]]);
  await window.evaluate((w) => {
    let maximized = false;
    let full = false;
    globalThis.asked = [];
    w.isMaximized = () => maximized;
    w.isFullScreen = () => full;
    w.setFullScreen = (value) => {
      asked.push(`full screen ${value}`);
      full = value;
      w.emit(value ? "enter-full-screen" : "leave-full-screen");
    };
    for (const action of ["minimize", "maximize", "unmaximize", "close"]) {
      w[action] = () => {
        asked.push(action);
        if (action.endsWith("maximize")) {
          maximized = action === "maximize";
          w.emit(action);
        }
      };
    }
  });
  const button = (title) => page.locator(".windowButtons").getByTitle(title, { exact: true });
  // Page code cannot press them.
  await page.evaluate(() => {
    for (const button of document.querySelectorAll(".windowButtons button")) button.click();
  });
  await button("Maximize").click();
  await button("Restore").focus();
  await page.keyboard.press("Enter");
  await button("Maximize").waitFor();
  await window.evaluate((w) => w.setFullScreen(true));
  await button("Restore").click();
  await button("Maximize").waitFor();
  await page.getByRole("button", { name: "Settings" }).click();
  await page.locator("dialog[open]").waitFor();
  await button("Minimize").click();
  await button("Close window").hover();
  assert.equal(
    await button("Close window").evaluate((node) => getComputedStyle(node).cursor),
    "pointer",
  );
  await page.keyboard.press("Escape");
  await page.locator("dialog[open]").waitFor({ state: "hidden" });
  await button("Close window").click();
  assert.deepEqual(await app.evaluate(() => asked), [
    "maximize",
    "unmaximize",
    "full screen true",
    "full screen false",
    "minimize",
    "close",
  ]);
  // A page that hangs, or crashed again soon after it was loaded again, cannot answer, so
  // the shell offers to close the window.
  assert.deepEqual(
    await app.evaluate(
      ({ BrowserWindow, dialog }) =>
        new Promise((resolve) => {
          const [window] = BrowserWindow.getAllWindows();
          const contents = window.webContents;
          const asked = [];
          contents.reload = () => asked.push("reloaded");
          // The page crashes twice while the first question is open.
          dialog.showMessageBox = async (_window, { buttons }) => {
            asked.push(buttons);
            if (asked.length === 1) {
              contents.isCrashed = () => true;
              for (let n = 0; n < 2; n++)
                contents.emit("render-process-gone", {}, { reason: "crashed" });
            }
            return { response: 0 };
          };
          window.emit("unresponsive");
          setTimeout(resolve, 100, asked);
        }),
    ),
    [["Wait", "Close window"], "reloaded", ["Reload", "Close window"], "reloaded"],
  );
  const closed = app.waitForEvent("close");
  await app
    .evaluate(({ BrowserWindow, dialog }) => {
      dialog.showMessageBox = async (_window, { buttons }) => ({
        response: buttons.indexOf("Close window"),
      });
      BrowserWindow.getAllWindows()[0].webContents.emit(
        "render-process-gone",
        {},
        { reason: "crashed" },
      );
    })
    .catch(() => {});
  await closed;
}

// Runs in the app before its own code. A signal ends the page at once, while
// forcefullyCrashRenderer only asks it to crash, and a system that collects crashes
// can keep it for long after that.
function troublePage(when) {
  if (!when) return;
  const { app } = require("electron");
  // Reach the limit of the start when the page is in the state to test.
  const later = globalThis.setTimeout;
  let limit;
  globalThis.setTimeout = (run, ms, ...rest) => {
    if (ms !== 30_000) return later(run, ms, ...rest);
    limit = run;
  };
  const moment = { empty: "did-start-loading", loading: "did-navigate" }[when];
  app.on("web-contents-created", (_event, contents) =>
    contents.once(moment ?? "did-finish-load", () => {
      if (when.startsWith("load")) return process.kill(contents.getOSProcessId(), "SIGKILL");
      if (when === "hung") contents.mainFrame.executeJavaScript("for (;;);");
      limit();
    }),
  );
}

// Two installations of the settings and data side by side, as a trial copy has them.
async function startedByCommand(root, env, rvw) {
  const homes = ["one", "two"].map((name) => {
    const home = join(root, name);
    const own = { ...env, AGENT_KEY: "hidden" };
    for (const key of ["HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_RUNTIME_DIR"]) {
      own[key] = join(home, key);
      mkdirSync(own[key], { recursive: true, mode: 0o700 });
    }
    const folder = join(home, "folder");
    mkdirSync(folder);
    writeFileSync(join(folder, `${name}.txt`), "First\nSecond\n");
    const options = { env: own, cwd: folder, encoding: "utf8", timeout: 40_000 };
    const run = async (...args) => (await promisify(execFile)(rvw, args, options)).stdout;
    const place = [{ path: `${name}.txt`, lines: [2, 2], quote: "Second" }];
    const show = async () => JSON.parse(await run("show", "--locations", JSON.stringify(place)));
    return { name, run, show, launch: join(own.HOME, "launch") };
  });
  const until = async (what, check) => {
    const end = Date.now() + 15_000;
    for (;;) {
      const found = await check();
      if (found) return found;
      assert.ok(Date.now() < end, `Waited for ${what}`);
      await wait(50);
    }
  };
  const lock = (home) => join(home.data, "desktop/SingletonLock");
  const pid = (home) => {
    try {
      return Number(readlinkSync(lock(home)).split("-").at(-1));
    } catch {}
  };
  const alive = (id) => {
    try {
      return process.kill(id, 0);
    } catch {}
  };
  const close = async (id) => {
    process.kill(id);
    await until("the app to close", () => !alive(id));
  };
  // The page itself says what is on screen.
  const reads = ({ name, run }, view) =>
    until(`${name}.txt on screen`, async () => {
      const context = JSON.parse(await run("context", "--view", view));
      return context.file === `${name}.txt` && context.visible;
    });
  try {
    const shown = await Promise.all(
      homes.flatMap((home) => [home.show(), home.run("open"), home.run("open", "rv_1")]),
    );
    for (const home of homes) {
      home.data = JSON.parse(await home.run("desktop"));
      assert.ok(alive(pid(home)));
    }
    assert.notEqual(pid(homes[0]), pid(homes[1]));
    assert.equal(shown.filter((text) => /in the Review Master window/.test(text)).length, 4);
    const [first] = homes;
    const id = pid(first);
    await reads(first, (await first.show()).view);
    assert.equal(pid(first), id);
    if (!mac) assert.doesNotMatch(readFileSync(`/proc/${id}/environ`, "utf8"), /AGENT_KEY/);
    await close(id);
    // The next page gets a new window at once.
    const started = performance.now();
    const { view } = await first.show();
    const took = performance.now() - started;
    assert.notEqual(pid(first), id);
    await reads(first, view);
    for (const home of homes) assert.ok(!existsSync(home.launch), "a browser opened");
    return took;
  } finally {
    for (const home of homes) {
      home.data ??= JSON.parse(await home.run("desktop"));
      const id = pid(home);
      if (id && alive(id)) await close(id);
      await home.run("stop");
    }
  }
}

// A person who starts the app from an icon sees only the box. The stand-in for it
// prints what it would show, because nobody is here to close it.
async function refusedStart(t, root, env, executablePath, install) {
  const rvw = join(root, "refused");
  const data = join(root, "refused-data");
  mkdirSync(data);
  install(rvw);
  const says = async (reason, extra = {}) => {
    const run = promisify(execFile)(executablePath, flags, {
      env: { ...env, ...extra },
      timeout: 10000,
    });
    const { code, stdout, stderr } = await run.catch((error) => error);
    // Electron ends with code 0 when it is asked to, as an app that opened does.
    const wanted = `instead of saying "${reason}". It printed: ${stdout}${stderr}`;
    assert.ok(!run.child.killed, `the app was ended after 10 s, ${wanted}`);
    assert.equal(code, 1, `the app opened and closed ${wanted}`);
    assert.ok(stdout, `the app showed no box ${wanted}`);
    assert.deepEqual(JSON.parse(stdout), ["Could not open Review Master", reason]);
    assert.ok(stderr.includes(`Could not open Review Master. ${reason}`), stderr);
  };
  await says(`Cannot run ${rvw}. Install Review Master again.`);
  const script = (text) => writeFileSync(rvw, `#!/bin/sh\n${text}\n`, { mode: 0o700 });
  script("echo 'rvw: The database is locked' >&2; exit 2");
  await says("The database is locked");
  // The daemon can also end after the command has found it.
  script(`echo '${JSON.stringify(data)}'`);
  const log = join(data, "daemon.log");
  let greet = (socket) => socket.destroy();
  const daemon = createServer((socket) => greet(socket)).listen(join(data, "daemon.sock"));
  t.after(() => daemon.close());
  await says(`rvw serve stopped. See ${log} and try again.`);
  // Or it refuses to pair the window. A person sees its reason, but never a key.
  let status, answer;
  let health = (response) => response.end("ok\n");
  const pages = createPages((request, response) => {
    if (request.url !== "/pair") return health(response);
    response.statusCode = status;
    if (answer) response.end(answer);
  });
  await new Promise((done) => pages.listen(0, "127.0.0.1", done));
  t.after(() => pages.close());
  const origin = `http://127.0.0.1:${pages.address().port}`;
  const ticket = `rvwt_${"a".repeat(64)}`;
  greet = (socket) => {
    socket.on("error", () => {});
    socket.write(`greeting\n${JSON.stringify({ origin, ticket })}\n`);
  };
  const failure = (message) => JSON.stringify({ error: { code: "internal", message } });
  for (const [code, text, reason] of [
    [503, failure("The database is locked"), "The database is locked"],
    [401, failure("Authentication required"), "rvw serve did not accept this window. Try again."],
    [500, failure(`Cannot use ${ticket}`), `See ${log} and try again.`],
    [500, "no JSON", `See ${log} and try again.`],
  ]) {
    [status, answer] = [code, text];
    await says(reason);
  }
  answer = null;
  for (const when of ["loading", "loaded", "hung"])
    await says("The page of the window stopped working. Try again.", { RVW_TEST_PAGE: when });
  const silent = `rvw serve is running but did not answer in time. See ${log} and try again. If that does not help, end that process.`;
  await says(silent, { RVW_TEST_PAGE: "waiting" });
  // An empty page is not a dead one.
  health = () => {};
  await says(silent, { RVW_TEST_PAGE: "empty" });
  let window;
  const pairing = greet;
  greet = (socket) => {
    window = socket;
    pairing(socket);
  };
  health = (response) => {
    window.destroy();
    response.destroy();
  };
  await says(`rvw serve stopped. See ${log} and try again.`);
  rmSync(join(data, "desktop"), { recursive: true });
  writeFileSync(join(data, "desktop"), "");
  await says(
    `Cannot create ${join(data, "desktop")} (EEXIST). Check the permissions of its directory and the free space, and try again.`,
  );
}

// The first whole line in view of a file made by `numbered`.
const firstLine = (page) =>
  page.locator(".code").evaluate((el) => {
    const { left, top } = el.getBoundingClientRect();
    const row = document.elementFromPoint(left + 150, top + 15).closest(".row");
    return /Line -?\d+/.exec(row.textContent)[0];
  });
const numbered = (first, last) =>
  Array.from({ length: last - first + 1 }, (_, i) => `Line ${first + i} \n`).join("");

const place = (app) =>
  app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].getBounds());

// Another build takes the place of the daemon under an open window.
async function updatedWhileOpen(phase, launch, { root, env, rvw, data, origin, folder, left }) {
  const { port } = new URL(origin);
  const start = (binary, port) =>
    execFileSync(binary, ["desktop"], { env: { ...env, RVW_PORT: port }, encoding: "utf8" });
  const cli = (...args) => execFileSync(rvw, args, { env, encoding: "utf8" });
  phase("another build");
  // The same version with other bytes is another build. The signature of a macOS
  // program is part of its bytes, and nothing may follow it.
  const newer = join(root, "newer");
  copyFileSync(rvw, newer);
  if (mac) execFileSync("codesign", ["--force", "--sign", "-", "--identifier", "newer", newer]);
  else appendFileSync(newer, "newer");
  assert.ok(!readFileSync(newer).equals(readFileSync(rvw)));
  // macOS looks a new program over at its first start, which takes a while.
  execFileSync(newer, ["--version"], { env });
  const opened = async () => {
    const { app, page } = await launch({ RVW_PORT: port });
    let said = "";
    app.process().stderr.on("data", (text) => {
      said += text;
    });
    // Once the process has ended and all of its output is here.
    const closed = once(app.process(), "close").then(() => said);
    return { app, page, closed };
  };

  // The port of a daemon that ended can take a moment to be free.
  const listen = async (server) => {
    for (const end = Date.now() + 10_000; ; await new Promise((done) => setTimeout(done, 50))) {
      try {
        server.listen(port, "127.0.0.1");
        return await once(server, "listening");
      } catch (error) {
        if (error.code !== "EADDRINUSE" || Date.now() > end) throw error;
      }
    }
  };

  // What a build that takes the place of the daemon does first.
  const mark = join(data, "replacing");
  const socket = join(data, "daemon.sock");
  const ends = async () => {
    writeFileSync(mark, "");
    const daemon = connect(socket).resume();
    daemon.write("stop\n");
    await once(daemon, "close");
  };

  // Opens the folder in a new window and presses c. The window opens on its last page, which
  // can show code too. Chromium drops keys until it has painted the page that takes its
  // place, which can be later than the page has its lines.
  const write = async (page) => {
    const paint = await page.addInitScript(reportPaint);
    await page.evaluate(() => {
      window.before = true;
    });
    assert.match(cli(folder), /window/);
    await page.waitForFunction(
      () =>
        !window.before &&
        document.querySelector(".source[data-presented], .source [data-presented]"),
      undefined,
      { polling: 50 },
    );
    await paint.dispose();
    await page.keyboard.press("c");
    return page.locator(".blurb textarea");
  };

  phase("port taken during an update");
  const { app, page, closed } = await opened();
  // It opens where the last one was closed, at the line that a person read. Others came
  // above it meanwhile.
  assert.deepEqual(await place(app), left);
  await page.locator(".source").filter({ hasText: "Line 200 " }).waitFor();
  assert.equal(await firstLine(page), "Line 200");
  const comment = await write(page);
  await comment.pressSequentially("Written ");
  await page.evaluate(() => {
    window.before = true;
  });
  const goesOn = async (text) => {
    await comment.pressSequentially(text);
    // The window refuses every request until it has found the next daemon, also the import.
    await page.waitForFunction(() =>
      import("/session.js")
        .then(({ owner }) => owner("inbox", { after: 0 }))
        .then(
          ({ ok }) => ok,
          () => false,
        ),
    );
    assert.equal(await page.evaluate(() => window.before), true);
  };
  // Whoever takes the port before the next daemon is there gets nothing.
  await ends();
  const asked = [];
  const stranger = createPages((request, response) => {
    // The browser of the other checks is open too.
    if (/Electron/.test(request.headers["user-agent"])) asked.push(request.url);
    response.end();
  });
  await listen(stranger);
  try {
    for (let i = 0; i < 3; i++) await page.waitForEvent("requestfailed");
    await page.locator(".messages").getByText("Reconnecting").waitFor();
  } finally {
    stranger.closeAllConnections();
    await new Promise((done) => stranger.close(done));
    assert.deepEqual(asked, []);
  }
  start(rvw, port);
  assert.ok(!existsSync(mark));
  await goesOn("during ");
  // The same build came back.
  const notice = page.locator(".messages .bar").filter({ hasText: "was updated. Close this" });
  assert.equal(await notice.count(), 0);

  phase("app updated while open");
  start(newer, port);
  await goesOn("two updates");
  const draft = "Written during two updates";
  assert.equal(await comment.inputValue(), draft);
  await notice.waitFor();
  // The page of an earlier build kept its drafts in the session storage. The other one
  // is damaged and full, and there is something in the first that is not a draft.
  await page.evaluate(() => {
    const drafts = { broken: null, ...JSON.parse(localStorage.getItem("rvw.drafts")) };
    sessionStorage.setItem("rvw.drafts", JSON.stringify(drafts));
    localStorage.setItem("rvw.drafts", "{");
    for (let size = 2 ** 23, n = 0; size >= 1; n++) {
      try {
        localStorage.setItem(`full${n}`, "x".repeat(size));
      } catch {
        size /= 2;
      }
    }
  });
  const file = join(folder, "example.txt");
  await comment.press("Escape");
  assert.match(execFileSync(newer, [file], { env, encoding: "utf8" }), /window/);
  await page.locator(".source").filter({ hasText: "Plain directory" }).first().waitFor();
  await page.evaluate(() => {
    for (const name of Object.keys(localStorage))
      if (name.startsWith("full")) localStorage.removeItem(name);
  });
  // With room again, a change of a draft leaves no older copy that could come back.
  await page.locator(".code .marker.draft").first().waitFor();
  await page.keyboard.press("c");
  await comment.press("End");
  await comment.press("Backspace");
  await comment.press("s");
  assert.equal(await comment.inputValue(), draft);
  assert.equal(await page.evaluate(() => sessionStorage.getItem("rvw.drafts")), null);
  // While someone writes, the pages below would only be offered.
  await comment.press("Escape");

  phase("link opened during an update");
  // A page that a link or a command asks for meanwhile waits for the next daemon. The
  // hardest moment is the one at which the window learns of the end: the load begins
  // before it, and its request comes after it. Or the request leaves just before it, and
  // nobody is there any more.
  // No such reviews exist, so that the page keeps the address.
  // The first page also loses its script, as when the daemon ends during a load.
  await page.route("**/assets/index-*.js", (route) => route.abort(), { times: 1 });
  await app.evaluate(({ BrowserWindow }) => {
    globalThis.failures = [];
    BrowserWindow.getAllWindows()[0].webContents.on("did-fail-load", (_event, _code, description) =>
      globalThis.failures.push(description),
    );
  });
  // Runs `act` with the socket of the window to its daemon.
  const withSocket = async (app, act, argument) => {
    const sockets = await app.evaluateHandle(() =>
      process
        ._getActiveHandles()
        .filter((it) => it.constructor.name === "Socket" && it.readable && it.writable),
    );
    const count = await sockets.evaluate((open) => open.length);
    assert.equal(count, 1, "not only the socket to the daemon is open");
    await app.evaluate(act, { sockets, argument });
  };
  // Opens a link when the daemon has ended, and lets the window learn of the end only
  // once the request has failed.
  const refused = async (app, path, then = () => {}) => {
    await withSocket(app, (_electron, { sockets: [socket] }) => {
      socket._handle.readStop();
      globalThis.learn = () => socket._handle.readStart();
    });
    await ends();
    then();
    const failure = await app.evaluate(({ app, BrowserWindow }, link) => {
      const failed = new Promise((done) => {
        BrowserWindow.getAllWindows()[0].webContents.once(
          "did-fail-load",
          (_event, _code, text) => {
            globalThis.learn();
            done(text);
          },
        );
      });
      app.emit("second-instance", {}, [], "", { link });
      return failed;
    }, origin + path);
    assert.equal(failure, "ERR_CONNECTION_REFUSED");
  };
  // Someone who begins to type while a page is on its way keeps the old page.
  await page.evaluate(() => {
    window.before = true;
  });
  const starts = await app.evaluateHandle(({ BrowserWindow }) => ({
    load: new Promise((done) =>
      BrowserWindow.getAllWindows()[0].webContents.once("did-start-navigation", () => done()),
    ),
  }));
  await withSocket(app, (_electron, { sockets: [socket] }) => {
    socket.prependOnceListener("end", () => socket.emit("data", Buffer.from("/r/rv_fff0\n")));
  });
  await ends();
  await starts.evaluate(({ load }) => load);
  await page.keyboard.press("c");
  const offer = page.locator(".messages .bar").filter({ hasText: "Ready to open · rv_fff0" });
  await offer.waitFor();
  start(newer, port);
  await goesOn(".");
  assert.equal(await comment.inputValue(), `${draft}.`);
  await comment.press("Backspace");
  await comment.press("Escape");
  await offer.getByLabel("Dismiss").click();
  for (const [path, way] of [
    ["/r/rv_fff1", "link"],
    ["/r/rv_fff2", "command"],
    ["/r/rv_fff3", "refused link"],
  ]) {
    if (way === "refused link") await refused(app, path);
    else {
      await withSocket(
        app,
        ({ app }, { sockets: [socket], argument: { path, way, origin } }) =>
          socket.prependOnceListener("end", () => {
            if (way === "link") app.emit("second-instance", {}, [], "", { link: origin + path });
            else socket.emit("data", Buffer.from(`${path}\n`));
          }),
        { path, way, origin },
      );
      await ends();
    }
    start(newer, port);
    // `waitForURL` would end at the refusal, which it can hear of only now.
    await page.waitForFunction((path) => location.pathname === path, path);
    await page.locator("#root > *").first().waitFor();
    // One that waits leaves the old page as it is. It does not fail and load again.
    if (way !== "refused link") assert.deepEqual(await app.evaluate(() => globalThis.failures), []);
    // A page that takes the place of the old one says so too, until it was dismissed.
    if (way === "link") await notice.getByLabel("Dismiss").click();
    else assert.equal(await notice.count(), 0);
  }

  phase("daemon stopped under an open window");
  // Left by a build that ended before its daemon was there.
  writeFileSync(mark, "");
  cli("stop");
  assert.doesNotMatch(await closed, /Could not open/);

  // Each time, the last window took the draft along.
  const resumed = async () => {
    const window = await opened();
    assert.equal(await (await write(window.page)).inputValue(), draft);
    return window;
  };

  phase("update that does not start");
  const { app: last, page: waiting } = await resumed();
  const short = 'ulimit -n 64 && exec "$0" desktop';
  const options = { env: { ...env, RVW_PORT: port }, stdio: "pipe" };
  assert.throws(() => execFileSync("sh", ["-c", short, newer], options), /open files/);
  const missing = waiting.locator(".messages").getByText("The update did not start");
  await missing.waitFor();
  // It goes on with the next daemon, whoever starts it.
  start(rvw, port);
  await missing.waitFor({ state: "detached" });
  assert.equal(await waiting.locator(".blurb textarea").inputValue(), draft);
  await waiting.keyboard.press("Escape");
  // It also says so where a page did not load, or lost its script. The mark goes once the
  // window has seen it.
  const fails = () => {
    const daemon = createServer((window) => {
      window.destroy();
      daemon.close();
      rmSync(mark, { force: true });
    });
    return daemon.listen(socket).unref();
  };
  // Asked through the app, because Playwright waits for the load that is held.
  const text = () =>
    last.evaluate(({ BrowserWindow }) =>
      BrowserWindow.getAllWindows()[0].webContents.mainFrame.executeJavaScript(
        "document.body.innerText",
      ),
    );
  for (const path of ["/r/rv_fff4", "/r/rv_fff8"]) {
    if (path.endsWith("4")) await refused(last, path, fails);
    else {
      const lost = Promise.withResolvers();
      await waiting.route(
        "**/assets/index-*.js",
        async (route) => {
          await ends();
          await once(fails(), "connection");
          await route.abort();
          lost.resolve();
        },
        { times: 1 },
      );
      await last.evaluate(({ app }, link) => {
        app.emit("second-instance", {}, [], "", { link });
      }, origin + path);
      await lost.promise;
    }
    const end = Date.now() + 5000;
    while (!(await text()).startsWith("The update did not start"))
      assert.ok(Date.now() < end, `the window shows "${await text()}"`);
    start(rvw, port);
    await waiting.waitForFunction((path) => location.pathname === path, path);
    await waiting.locator("#root > *").first().waitFor();
  }
  // A page that is still loading comes up, and says it itself. It says it once: the first
  // build came back in between, which took back what there was to say before.
  const held = Promise.withResolvers();
  const answer = Promise.withResolvers();
  await waiting.route(
    "**/assets/index-*.js",
    async (route) => {
      const response = await route.fetch();
      held.resolve();
      await answer.promise;
      await route.fulfill({ response });
    },
    { times: 1 },
  );
  await last.evaluate(({ app }, link) => {
    app.emit("second-instance", {}, [], "", { link });
  }, `${origin}/r/rv_fff7`);
  await held.promise;
  await waiting.evaluate(() => {
    globalThis.told = new Promise((done) => document.addEventListener("rvw-stopped", done));
  });
  assert.throws(() => execFileSync("sh", ["-c", short, newer], options), /open files/);
  await waiting.evaluate(() => globalThis.told.then(() => {}));
  answer.resolve();
  await missing.waitFor();
  // Said again, as when the page is drawn just before its load ends, it is still there once.
  await waiting.evaluate(() => {
    globalThis.told = new Promise((done) => document.addEventListener("rvw-stopped", done));
  });
  await last.evaluate(({ BrowserWindow }) => {
    BrowserWindow.getAllWindows()[0].webContents.emit("did-finish-load");
  });
  await waiting.evaluate(() => globalThis.told.then(() => {}));
  assert.equal(await missing.count(), 1);
  start(rvw, port);
  await missing.waitFor({ state: "detached" });

  phase("page that never loads");
  await waiting.route("**/assets/index-*.js", (route) => route.abort());
  let loads = 0;
  waiting.on("request", (request) => {
    if (request.isNavigationRequest()) loads++;
  });
  const gaveUp = last.evaluate(
    ({ BrowserWindow }) =>
      new Promise((done) => {
        BrowserWindow.getAllWindows()[0].webContents.once("gave-up", () => done());
      }),
  );
  // Not in step, because this process answers the requests of the page.
  await Promise.all([gaveUp, promisify(execFile)(rvw, [folder], { env })]);
  assert.equal(loads, 6);
  await waiting.unroute("**/assets/index-*.js");
  cli(folder);
  await waiting.locator(".source").first().waitFor();
  // That load worked, so another one can lose its script. The page that is opened next
  // comes after the lost one is back, so that neither takes the place of the other.
  await waiting.route("**/assets/index-*.js", (route) => route.abort(), { times: 1 });
  await last.evaluate(({ app, BrowserWindow }, origin) => {
    const contents = BrowserWindow.getAllWindows()[0].webContents;
    globalThis.shown = [];
    contents.on("did-navigate", (_event, url) => globalThis.shown.push(url.slice(-4)));
    for (const id of ["fff5", "fff6"])
      app.emit("second-instance", {}, [], "", { link: `${origin}/r/rv_${id}` });
  }, origin);
  await waiting.waitForFunction(() => location.pathname === "/r/rv_fff6");
  await waiting.locator("#root > *").first().waitFor();
  assert.deepEqual(await last.evaluate(() => globalThis.shown), ["fff5", "fff5", "fff6"]);

  phase("update that refuses the window");
  const session = await waiting.evaluate(async () => {
    globalThis.owner = (await import("/session.js")).owner;
    return localStorage.getItem("rvw.browser");
  });
  await ends();
  const pages = createPages((request, response) => {
    // The browser of the other checks would not ask again after a 401.
    response.statusCode = /Electron/.test(request.headers["user-agent"]) ? 401 : 503;
    response.end('{"error":{"code":"unauthorized","message":"Authentication required"}}');
  });
  await listen(pages);
  const daemon = createServer((window) => {
    window.on("error", () => {}).resume();
    window.write(`greeting\n${JSON.stringify({ origin, ticket: "rvwt_" })}\n`);
  }).listen(socket);
  // A failure from here on ends the test, although both still listen.
  pages.unref();
  daemon.unref();
  await waiting.locator(".messages").getByText("Close it and open it again").first().waitFor();
  // What the person does next gives no other instruction.
  const said = () => globalThis.owner("inbox", { after: 0 }).catch((error) => error.message);
  assert.match(await waiting.evaluate(said), /Close it and open it again/);
  // It has dropped its session, which a later phase revokes.
  await waiting.evaluate((session) => localStorage.setItem("rvw.browser", session), session);
  await last.close();
  pages.closeAllConnections();
  pages.close();
  daemon.close();

  phase("page that crashes, and update at another address");
  const { app: crashing, page: written, closed: moved } = await resumed();
  await written.keyboard.press("Escape");
  // A page that crashes as it loads comes back by itself, and the command is answered. One
  // that crashes again is not loaded for ever, and the next page still opens. A minute
  // later, a page that crashes as it is left does not take the next one along.
  await crashing.evaluate(({ BrowserWindow, dialog }) => {
    const contents = BrowserWindow.getAllWindows()[0].webContents;
    globalThis.questions = [];
    // A question that is taken back is answered as if it was cancelled.
    dialog.showMessageBox = (_window, { message, signal }) => {
      globalThis.questions.push({ message, signal });
      return new Promise((done) => signal.addEventListener("abort", () => done({ response: 0 })));
    };
    const reload = contents.reload.bind(contents);
    globalThis.reloads = 0;
    contents.reload = () => {
      globalThis.reloads++;
      reload();
    };
    globalThis.gone = 0;
    contents.on("render-process-gone", () => globalThis.gone++);
  });
  const questions = () =>
    crashing.evaluate(() =>
      globalThis.questions.map(({ message, signal }) => [message, signal.aborted]),
    );
  const shows = () =>
    crashing.evaluate(async ({ BrowserWindow }) => {
      const contents = BrowserWindow.getAllWindows()[0].webContents;
      const drawn = '!!document.querySelector("#root > *")';
      return {
        // The page can change the rest of its address.
        folder: new URL(contents.getURL()).hash,
        gone: globalThis.gone,
        drawn: !contents.isCrashed() && (await contents.executeJavaScript(drawn)),
      };
    });
  const another = join(root, "another");
  mkdirSync(another);
  let before = await shows();
  for (const [target, moment, gone, drawn] of [
    [another, "did-navigate", 1, true],
    [folder, "did-navigate", 2, false],
    [another, undefined, 2, true],
    [folder, "next page is asked for", 3, true],
  ]) {
    await crashing.evaluate(({ BrowserWindow }, moment) => {
      const contents = BrowserWindow.getAllWindows()[0].webContents;
      const crash = () => process.kill(contents.getOSProcessId(), "SIGKILL");
      if (moment === "did-navigate") contents.once(moment, crash);
      if (moment !== "next page is asked for") return;
      const now = performance.now.bind(performance);
      performance.now = () => now() + 60_000;
      const load = contents.loadURL;
      contents.loadURL = (url) => {
        contents.loadURL = load;
        crash();
        return contents.loadURL(url);
      };
    }, moment);
    assert.match(cli(target), /window/);
    const now = await shows();
    assert.deepEqual([now.gone, now.drawn], [gone, drawn]);
    assert.notEqual(now.folder, before.folder);
    before = now;
  }
  // The question about the second crash went when the next page was there, and its answer
  // did nothing to that page. macOS does not ask.
  const second = ["The page stopped working.", true];
  if (!mac) assert.deepEqual(await questions(), [second]);
  assert.equal(await crashing.evaluate(() => globalThis.reloads), 0);
  // Without a daemon the page cannot load again, and the window says so until it can.
  await ends();
  await crashing.evaluate(({ BrowserWindow }) => {
    const contents = BrowserWindow.getAllWindows()[0].webContents;
    const gone = new Promise((done) => contents.once("render-process-gone", () => done()));
    process.kill(contents.getOSProcessId(), "SIGKILL");
    return gone;
  });
  const waits = (await questions()).at(-1);
  if (!mac) assert.match(waits.join(), /Review Master is not running.*,false/);
  await crashing.evaluate(({ BrowserWindow }) => {
    globalThis.back = new Promise((done) =>
      BrowserWindow.getAllWindows()[0].webContents.once("whole", () => done()),
    );
  });
  start(rvw, port);
  await crashing.evaluate(() => globalThis.back);
  assert.equal((await shows()).drawn, true);
  // A page that hung for a while also answers for itself again.
  await crashing.evaluate(({ BrowserWindow }) => {
    for (const event of ["unresponsive", "responsive"])
      BrowserWindow.getAllWindows()[0].emit(event);
  });
  const hung = ["The page is not responding.", true];
  if (!mac) assert.deepEqual(await questions(), [second, [waits[0], true], hung]);
  // After the crashes, Playwright can still name the page before. The window and the page
  // say which one is there: the folder that was opened last. The page can change the rest
  // of its address between the two answers, and only the part after "#" names the folder.
  const shown = await crashing.evaluate(async ({ BrowserWindow }) => {
    const contents = BrowserWindow.getAllWindows()[0].webContents;
    return [contents.getURL(), await contents.mainFrame.executeJavaScript("location.href")];
  });
  const opens = (address) => {
    const id = /#explore=(\w+)/.exec(address)?.[1];
    return id && JSON.parse(readFileSync(join(data, "explorations", id), "utf8")).repo;
  };
  // Which page each one names, for a failure.
  const known = { shown, playwright: written.url() };
  const says = () =>
    JSON.stringify(Object.entries(known).map(([who, at]) => [who, at, [at].flat().map(opens)]));
  const [hash, inPage] = shown.map((address) => new URL(address).hash);
  assert.equal(hash, inPage, says());
  assert.equal(opens(shown[0]), realpathSync(folder), says());
  await ends();
  start(rvw, "0");
  assert.match(await moved, /Could not open Review Master. .* has another address now. Open it/);
  const saved = JSON.parse(readFileSync(join(data, "desktop/window.json"), "utf8"));
  known.saved = saved.path;
  const url = new URL(shown[0]);
  // The page adds its place, if it has one yet.
  assert.equal(saved.path.split("&place=")[0], url.pathname + url.hash, says());
  cli("stop");
  start(rvw, port);
}

async function installed(t, part, pages, phase) {
  const { root, prefix, env, runtime, executablePath, resources, rvw } = installation();
  const plain = join(root, "plain");
  mkdirSync(plain);
  writeFileSync(join(plain, "example.txt"), "Plain directory");
  const cli = (...args) => execFileSync(rvw, args, { encoding: "utf8", env, cwd: plain });
  let app, browser, tab;
  t.after(async () => {
    const started = performance.now();
    try {
      await Promise.all([browser?.close(), app?.close()]);
    } finally {
      try {
        if (existsSync(rvw)) cli("stop");
      } finally {
        rmSync(root, { recursive: true, force: true });
        t.diagnostic(`cleanup ${Math.round(performance.now() - started)} ms`);
      }
    }
  });

  execFileSync(process.execPath, ["desktop/package.mjs", prefix]);
  assert.equal(readFileSync(rvw).equals(readFileSync("target/release/rvw")), true);
  // The offer of an index would lie over what the other checks click.
  cli("config", "set", "index.build=never");
  // So would a summary. "browser reading a review" has the default.
  cli("config", "set", "viewer.open_summary=never");
  const notices = readFileSync(join(resources, "THIRD-PARTY-NOTICES.txt"), "utf8");
  assert.match(notices, /Electron 45.7.0/);
  assert.ok(notices.includes(readFileSync("scripts/licenses/symbols", "utf8").trim()));
  if (mac) {
    const plist = join(runtime, "Info.plist");
    const field = (name) =>
      execFileSync("plutil", ["-extract", name, "raw", plist], { encoding: "utf8" }).trim();
    assert.equal(field("CFBundleDisplayName"), "Review Master");
    assert.equal(field("CFBundleExecutable"), "Electron");
    assert.ok(existsSync(join(resources, field("CFBundleIconFile"))));
  } else {
    const entry = join(prefix, "share/applications/review-master.desktop");
    const desktop = readFileSync(entry, "utf8");
    assert.ok(desktop.includes(`Exec="${executablePath}" %u`));
    assert.match(desktop, /Name=Review Master\n/);
    assert.match(desktop, /StartupWMClass=review-master\n/);
    assert.match(desktop, /Icon=review-master\n/);
    assert.ok(
      readFileSync(join(prefix, "share/icons/hicolor/256x256/apps/review-master.png")).equals(
        readFileSync("desktop/review-master.png"),
      ),
    );
  }

  // Everything that the app asks of another machine comes here, also what Chromium asks
  // by itself. Its own daemon is on this machine, and Chromium goes there directly.
  const outside = [];
  const others = createPages((request, response) => {
    outside.push(request.url);
    response.writeHead(502).end();
  });
  others.on("connect", (request, socket) => {
    outside.push(request.url);
    socket.end("HTTP/1.1 502 Bad Gateway\r\n\r\n");
  });
  await new Promise((done) => others.listen(0, "127.0.0.1", done));
  t.after(() => others.close());

  const actionTimeout = 5000;
  const launch = async (startup = false, extra = {}) => {
    app = await _electron.launch({
      executablePath,
      env: { ...env, ...extra },
      args: [...flags, `--proxy-server=http://127.0.0.1:${others.address().port}`],
      chromiumSandbox: true,
      timeout: 15000,
    });
    assert.ok(!app.process().spawnargs.includes("--no-sandbox"));
    assert.ok(!app.process().spawnargs.some((arg) => /rvwt_|rvwb_/.test(arg)));
    const page = await app.firstWindow({ timeout: 10000 });
    page.setDefaultTimeout(actionTimeout);
    pages.window = page;
    if (!startup) await page.locator("#root > *").first().waitFor();
    assert.equal(app.windows().length, 1);
    return page;
  };
  // Draw the code in its own layer, as macOS does. It changes what the wheel
  // hits at an edge. The app keeps the Linux default.
  const args = [...flags, "--enable-prefer-compositing-to-lcd-text"];
  const openBrowser = (options) =>
    chromium.launch({ channel: "chrome", chromiumSandbox: true, env, args, ...options });
  const openTab = async () => {
    browser = await openBrowser();
    tab = await browser.newPage();
    pages.browser = tab;
    tab.setDefaultTimeout(5000);
  };
  const pairBrowser = async () => {
    const file = readFileSync(join(env.HOME, "launch"), "utf8");
    assert.ok(file.startsWith(JSON.parse(cli("desktop"))) && !file.includes("rvwt_"));
    await tab.goto(pathToFileURL(file).href, { waitUntil: "commit" });
  };
  if (part === "2") {
    await openTab();
    cli("config", "set", "browser.open=true");
    cli("open", "--browser");
    await pairBrowser();
    await tab.locator(".launcher .queue h2").waitFor();
    await motion(tab);
    const setup = { root, env, rvw, cli, browser, openBrowser, tab, pairBrowser };
    await reviewsInBrowser(t, phase, setup);
    return;
  }

  // GNOME's settings are often installed on other desktops, with their default of
  // Close alone. "window buttons" checks that KDE still gets all three.
  const gsettings = (layout) =>
    writeFileSync(join(root, "gsettings"), `#!/bin/sh\necho "'${layout}'"\n`, { mode: 0o700 });
  gsettings("appmenu:close");
  phase("desktop launch and pairing");
  const start = performance.now();
  let page = await launch(false, { XDG_CURRENT_DESKTOP: "KDE", WAYLAND_DISPLAY: "wayland-0" });
  const cold = performance.now() - start;
  const origin = new URL(page.url()).origin;
  const data = JSON.parse(cli("desktop"));
  assert.ok(data.startsWith(root));
  if (!mac) {
    const handle = await app.evaluate(({ BrowserWindow }) =>
      BrowserWindow.getAllWindows()[0].getNativeWindowHandle().readUInt32LE(),
    );
    const properties = execFileSync("xprop", ["-id", String(handle), "WM_CLASS", "_NET_WM_ICON"], {
      env,
      encoding: "utf8",
    });
    assert.match(properties, /WM_CLASS.*"review-master"/i);
    assert.match(properties, /_NET_WM_ICON\(CARDINAL\)/);
  }
  const metrics = await app.evaluate(({ app }) =>
    app.getAppMetrics().map((m) => m.memory.workingSetSize),
  );
  t.diagnostic(
    `Cold start ${cold.toFixed(0)} ms, ${metrics.length} Electron processes, summed working sets ${(metrics.reduce((a, b) => a + b) / 1024).toFixed(1)} MiB`,
  );
  assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  assert.deepEqual(await page.evaluate(() => [typeof require, typeof process, typeof Buffer]), [
    "undefined",
    "undefined",
    "undefined",
  ]);
  const sessions = () => JSON.parse(cli("sessions"));
  assert.equal(sessions().length, 1);
  const id = sessions()[0].id;
  const owner = (page) =>
    page.evaluate(async () => {
      const { owner } = await import("/session.js");
      return (await owner("get_setting", { setting: "server.port" })).status;
    });
  assert.equal(await owner(page), 200);
  await motion(page);
  async function titleBar(selector, compact = false) {
    const ready = ({ selector, compact }) => {
      if (compact && Math.abs(innerWidth - 320) > 1) return false;
      const el = document.querySelector(selector);
      if (!el) return false;
      // macOS draws its own buttons. Elsewhere the shell draws a group on each side.
      const overlay = navigator.windowControlsOverlay;
      const groups = [...document.querySelectorAll(".windowButtons")];
      const area = groups.length
        ? {
            left: groups[0].getBoundingClientRect().right,
            right: groups[1].getBoundingClientRect().left,
            bottom: groups[1].getBoundingClientRect().bottom,
          }
        : overlay?.visible && overlay.getTitlebarAreaRect();
      const rect = el.getBoundingClientRect();
      const launcher = el.closest(".launcher");
      const controls = [...el.querySelectorAll("input,button,select,a")].filter(
        (node) => node.getClientRects().length,
      );
      return (
        area &&
        area.right > area.left &&
        area.right - area.left < innerWidth &&
        rect.top === 0 &&
        (launcher
          ? rect.left === 0 &&
            rect.right >= launcher.clientWidth - 1 &&
            controls.every((node) => {
              const box = node.getBoundingClientRect();
              return (
                box.bottom <= innerHeight &&
                box.left >= -1 &&
                box.right <= innerWidth + 1 &&
                (box.top >= area.bottom - 1 ||
                  (box.left >= area.left - 1 && box.right <= area.right + 1))
              );
            })
          : rect.left >= area.left - 1 && rect.right <= area.right + 1) &&
        rect.bottom >= area.bottom - 1 &&
        el.scrollWidth <= el.clientWidth + 1 &&
        (launcher || getComputedStyle(el).getPropertyValue("app-region") !== "drag") &&
        getComputedStyle(el, launcher ? null : "::before").getPropertyValue("app-region") ===
          "drag" &&
        controls.length > 0 &&
        controls.every(
          (node) => getComputedStyle(node).getPropertyValue("app-region") === "no-drag",
        )
      );
    };
    // Size, zoom and the native overlay can arrive in different frames.
    // Share the two existing waits so all geometry must agree at once.
    await page.waitForFunction(
      ready,
      { selector, compact },
      {
        timeout: compact ? 2 * actionTimeout : actionTimeout,
      },
    );
  }
  const history = () =>
    app.evaluate(({ BrowserWindow }) => {
      const nav = BrowserWindow.getAllWindows()[0].webContents.navigationHistory;
      return nav.getAllEntries().map((entry) => new URL(entry.url).pathname);
    });
  assert.deepEqual(await history(), ["/"]);
  await page.getByText("Reviews come from a coding agent").waitFor();
  const headings = await page
    .locator(".launcher h2")
    .evaluateAll((all) => all.map((heading) => heading.getBoundingClientRect().top));
  assert.ok(Math.abs(headings[0] - headings[1]) < 0.5, `the headings are at ${headings}`);
  assert.equal(await page.goBack(), null);
  await page.locator(".launcher .queue h2").waitFor();
  phase("whole-window zoom");
  const ratio = await page.evaluate(() => devicePixelRatio);
  // Send the keys through Electron, as the keyboard does.
  const zoom = async (keyCode, factor, modifiers = [mac ? "meta" : "control"]) => {
    await app.evaluate(
      ({ BrowserWindow }, { keyCode, modifiers }) => {
        const contents = BrowserWindow.getAllWindows()[0].webContents;
        for (const type of ["keyDown", "keyUp"]) {
          contents.sendInputEvent({ type, keyCode, modifiers });
        }
      },
      { keyCode, modifiers },
    );
    // On a timer, because the page can be holding its animation frames.
    await page.waitForFunction(
      (wanted) => Math.abs(devicePixelRatio - wanted) < 0.015,
      ratio * factor,
      { polling: 20 },
    );
  };
  await zoom("=", 1.1);
  await zoom("+", 1.25, [mac ? "meta" : "control", "shift"]);
  await zoom("-", 1.1);
  await zoom("0", 1);
  await zoom("-", 0.9, ["control", "isKeyPad"]);
  await zoom("+", 1, ["control", "isKeyPad"]);
  await zoom("-", 0.9, ["control"]);
  await zoom("0", 1, ["control"]);
  await page.locator(".launcher .queue h2").waitFor();
  await titleBar(".launcher header");
  const launcher = await app.browserWindow(page);
  await launcher.evaluate((w) => {
    w.setSize(640, 520);
    w.webContents.setZoomFactor(2);
  });
  const nativeGeometry = () =>
    launcher.evaluate((w) => ({ size: w.getSize(), zoom: w.webContents.getZoomFactor() }));
  try {
    await titleBar(".launcher header", true);
    const { size, zoom } = await nativeGeometry();
    assert.deepEqual(size, [640, 520]);
    assert.ok(Math.abs(zoom - 2) < 0.01);
  } catch (error) {
    // The main process may report the requested size and zoom before
    // Chromium applies them. Capture each independently, even on a stall.
    const state = { native: null, page: null };
    await Promise.race([
      Promise.allSettled([
        nativeGeometry().then((value) => {
          state.native = value;
        }),
        page
          .evaluate(() => ({
            size: [innerWidth, innerHeight],
            scale: devicePixelRatio,
            buttons: [...document.querySelectorAll(".windowButtons")].map((node) =>
              node.getBoundingClientRect().toJSON(),
            ),
          }))
          .then((value) => {
            state.page = value;
          }),
      ]),
      new Promise((resolve) => setTimeout(resolve, 500).unref()),
    ]);
    t.diagnostic(`Compact launcher ${JSON.stringify(state)}`);
    throw error;
  }
  // The next window has the size of this one. The steps in it need the side panel.
  await launcher.evaluate((w) => {
    w.webContents.setZoomFactor(1);
    w.setSize(1280, 840);
  });
  phase("window buttons");
  if (!mac) await windowButtons(app, page, launcher);
  await app.close();
  app = null;

  // In this disposable installation hold the first load until the real CLI request
  // reaches the control socket. Readline still buffers it for the normal loop.
  phase("desktop startup overlap");
  const main = join(resources, "app/main.cjs");
  const original = readFileSync(main, "utf8");
  const pair = "await pair(page, first.ticket);";
  assert.ok(original.includes(pair));
  const installMain = (source) => {
    writeFileSync(main, source);
    if (mac)
      execFileSync("codesign", ["--force", "--sign", "-", join(prefix, "Review Master.app")]);
  };
  installMain(
    original.replace(
      pair,
      `const request = new Promise(resolve => first.socket.once("data", resolve)); ${pair} await request;`,
    ),
  );
  // A stand-in for a GNOME desktop with Close on the left.
  gsettings("close:minimize,maximize");
  page = await launch(true, { XDG_CURRENT_DESKTOP: "GNOME" });
  const source = (text) => page.locator(".source").filter({ hasText: text }).first().waitFor();
  const window = await app.browserWindow(page);
  // Electron ignores a zoom until its main process has the first document, and
  // Playwright can know of that document sooner. Nobody can press the keys that
  // early: the window is hidden until the reader has loaded.
  await window.evaluate(
    ({ webContents }) =>
      webContents.getURL() || new Promise((done) => webContents.once("did-navigate", () => done())),
  );
  // No client has run in this window yet, and it zooms.
  assert.deepEqual(
    await window.evaluate((w) =>
      ["=", "0"].map((key) => {
        const input = { type: "keyDown", key, control: true };
        w.webContents.emit("before-input-event", { preventDefault() {} }, input);
        return Math.round(w.webContents.getZoomFactor() * 100);
      }),
    ),
    [110, 100],
  );
  const startupTiming = await page.addInitScript(traceStartup);
  phase("startup folder to visible source");
  await checkHandoff(t, page, window, async (state, elapsed) => {
    const reply = execFileSync(rvw, ["."], { encoding: "utf8", env, cwd: plain, stdio: "pipe" });
    state.cliMs = elapsed();
    assert.ok(reply.includes("window"));
    await source("Plain directory");
    state.visibleMs = elapsed();
    // A fragment change can succeed on the old build. Require two documents.
    assert.equal(state.documents, 2);
    // Starting the reader with no search must not draw the Find overview.
    // Use the recorded milestones. A stalled renderer cannot answer another query.
    assert.ok(state.stages?.overview !== undefined);
    assert.ok(state.stages.inserted !== undefined);
    assert.equal(state.stages.emptyFind, undefined);
    // Removing the init script also needs a responsive renderer. Use the
    // remainder of the source deadline and report the same milestones.
    const remaining = actionTimeout - (elapsed() - state.cliMs);
    await Promise.race([
      startupTiming.dispose(),
      new Promise((_, reject) =>
        setTimeout(
          reject,
          Math.max(0, remaining),
          new DOMException("Startup cleanup", "TimeoutError"),
        ).unref(),
      ),
    ]);
  });
  await titleBar(".top");
  if (!mac)
    assert.deepEqual(await buttonTitles(page), [["Close window"], ["Minimize", "Maximize"]]);
  const opened = new URL(page.url()).pathname;
  assert.deepEqual(await history(), ["/", opened]);
  await page.goBack();
  await page.locator(".launcher .queue h2").waitFor();
  assert.equal(await page.goBack(), null);
  await page.goForward();
  await source("Plain directory");
  phase("directory setup");
  const other = join(root, "other");
  mkdirSync(other);
  writeFileSync(join(other, "a.txt"), "Another directory");
  writeFileSync(join(other, "b.txt"), "Selected file");
  // The start page opens a typed path, one that the arrows choose, and one from the system.
  // Keys that come before it is painted are lost.
  const paint = await page.addInitScript(reportPaint);
  const input = page.locator(".launcher input");
  const startPage = async () => {
    assert.match(cli("open"), /window/);
    await page.locator(".launcher .queue:has(h2[data-presented])").waitFor();
  };
  await startPage();
  await input.fill("~/../other");
  await input.press("Enter");
  await source("Another directory");
  await startPage();
  const row = page.locator(".launcher .repository");
  const second = row.nth(1);
  await second.waitFor();
  for (let i = 0; i < 2; i++) await input.press("ArrowDown");
  assert.match(await second.getAttribute("class"), /chosen/);
  assert.equal(
    await input.getAttribute("aria-activedescendant"),
    await second.locator("button").first().getAttribute("id"),
  );
  const last = (await second.locator("strong").textContent()) === "other" ? other : plain;
  await input.press("Enter");
  await source(last === other ? "Another directory" : "Plain directory");
  await app.evaluate(({ dialog }, folder) => {
    dialog.showOpenDialog = async () => ({ filePaths: [folder] });
  }, plain);
  await startPage();
  await page.getByRole("button", { name: "Open a folder…" }).click();
  await source("Plain directory");
  await paint.dispose();
  phase("normal folder to visible source");
  assert.match(cli(other), /window/);
  await source("Another directory");
  phase("navigation and rapid opens");
  await page.locator('.file[data-path="b.txt"]').click();
  await source("Selected file");
  assert.match(cli(join(other, "a.txt")), /window/);
  await source("Another directory");
  assert.match(cli(join(other, "b.txt")), /window/);
  assert.match(cli("."), /window/);
  await source("Plain directory");
  // Each one can stop the page of the one before it.
  for (let i = 0; i < 10; i++) assert.match(cli(i % 2 ? "." : other), /window/);
  await source("Plain directory");
  assert.match(cli("open"), /window/);
  await page.locator(".launcher .queue h2").waitFor();
  assert.equal(app.windows().length, 1);
  assert.equal(await owner(page), 200);
  phase("desktop permissions");
  if (!mac && process.env.RVW_TEST_XVFB === "1") {
    // Exercise Electron's permission policy on the private X server only.
    const sample = "Line 1 · 🍐\nLine 2";
    await page.evaluate(
      (text) =>
        navigator.clipboard.write([
          new ClipboardItem({
            "text/plain": Promise.resolve(new Blob([text], { type: "text/plain" })),
          }),
        ]),
      sample,
    );
    assert.equal(await app.evaluate(({ clipboard }) => clipboard.readText()), sample);
    await assert.rejects(
      page.evaluate(() => navigator.clipboard.readText()),
      /denied|NotAllowedError/i,
    );
  }
  const prefs = await window.evaluate((w) => w.webContents.getLastWebPreferences());
  assert.equal(prefs.sandbox, true);
  assert.equal(prefs.contextIsolation, true);
  assert.equal(prefs.nodeIntegration, false);
  assert.ok((await app.evaluate(({ app }) => app.getPath("userData"))).startsWith(root));
  assert.ok(!existsSync(join(env.HOME, "launch")));
  phase("desktop links");
  await window.evaluate((w) => w.hide());
  const review = `${origin}/r/rv_ab/Follow_Stock-Order_42`;
  for (const link of [`${origin}/r/rv_ab/it_1`, review]) {
    await promisify(execFile)(executablePath, [...flags, link], { env, timeout: 10000 });
    await page.waitForURL(link);
  }
  const checkWindow = async () => {
    assert.equal(app.windows().length, 1);
    assert.equal(await window.evaluate((w) => w.isVisible()), true);
  };
  await checkWindow();
  assert.match(cli("open", "rv_1"), /window/);
  await page.waitForURL(`${origin}/r/rv_1`);
  phase("desktop directory");
  await checkHandoff(t, page, window, async (state) => {
    // Layout and focus can precede the first frame, when Chromium can still
    // drop input. Tag the actual text before paint, as in measure.mjs.
    const timing = await page.addInitScript(reportPaint);
    assert.match(cli("."), /window/);
    await page.waitForURL((url) => url.hash.startsWith("#explore="));
    state.directoryLoaded = true;
    await page
      .locator(".code [data-presented]")
      .filter({ hasText: /^Plain directory$/ })
      .waitFor();
    await checkWindow();
    phase("queue focus");
    assert.match(cli("open"), /window/);
    await page.waitForURL(`${origin}/`);
    state.queueLoaded = true;
    await page.locator(".launcher .queue:has(h2[data-presented])").waitFor();
    await timing.dispose();
    await checkWindow();

    // Check the focus from the handoff without clicking to give it focus.
    await page.waitForFunction(
      () => document.visibilityState === "visible" && document.hasFocus(),
      undefined,
      { polling: 50 },
    );
    const expected = [
      [true, false, "KeyP"],
      [true, true, "KeyP"],
      [true, true, "KeyF"],
      [false, false, "F12"],
    ];
    const observed = await page.evaluateHandle((expected) => {
      const keys = [];
      const delivery = [];
      window.addEventListener("keydown", (event) => {
        if (event.key === "Shift" || event.key === "Control") return;
        const trusted = event.isTrusted;
        const focused = document.hasFocus();
        const visible = document.visibilityState === "visible";
        const index = expected.findIndex(
          ([ctrl, shift, code]) =>
            ctrl === event.ctrlKey && shift === event.shiftKey && code === event.code,
        );
        // Number the four shortcuts in order. Zero means an unexpected key.
        delivery.push({ shortcut: index + 1, trusted, focused, visible });
        if (!trusted || !focused || !visible) return;
        keys.push([event.ctrlKey, event.shiftKey, event.code]);
      });
      return { keys, delivery };
    }, expected);
    state.before = await nativeState(window);
    assert.ok(state.before.focused && state.before.contentsFocused);
    phase("trusted shortcuts");
    state.pressed = 0;
    for (const key of ["Control+p", "Control+Shift+p", "Control+Shift+f", "F12"]) {
      await page.keyboard.press(key);
      state.pressed++;
    }
    state.after = await nativeState(window);
    const { keys, delivery } = await observed.jsonValue();
    state.delivery = delivery;
    assert.ok(state.after.focused && state.after.contentsFocused);
    assert.deepEqual(keys, expected);
  });
  phase("permissions and link policy");
  assert.equal(await page.evaluate(() => Notification.requestPermission()), "denied");
  await app.evaluate(({ shell }) => {
    globalThis.links = [];
    shell.openExternal = async (url) => {
      globalThis.links.push(url);
    };
  });
  // A load that the window refuses can start as well. Those of other sites are not
  // counted here: `links` has them.
  await window.evaluate((w, origin) => {
    globalThis.went = [];
    w.webContents.on("did-start-navigation", ({ url, isMainFrame, isSameDocument }) => {
      if (isMainFrame && !isSameDocument && new URL(url).origin === origin)
        globalThis.went.push(url);
    });
  }, origin);
  const click = (href, target) =>
    page.evaluate(
      ({ href, target }) => {
        const link = document.createElement("a");
        Object.assign(link, { href, target });
        document.body.append(link);
        link.click();
      },
      { href, target },
    );
  await click("https://example.org/test", "_self");
  await click("http://example.org/", "_blank");
  await click("file:///etc/hosts", "_blank");
  await click("mailto:nobody@example.org", "_self");
  await click("data:text/html,bad", "_blank");
  await click("custom:action", "_blank");
  // Its own address opens only where there is a page of the app.
  for (const path of ["/api/schema", "/nothing-here", "/pair#junk", "/r/"])
    await click(origin + path, "_blank");
  // The local link unloads this renderer. Let evaluate return before navigating
  // without waiting for another animation frame in the queue.
  await page.evaluate((href) => {
    const link = document.createElement("a");
    Object.assign(link, { href, target: "_blank" });
    document.body.append(link);
    scheduler.postTask(() => link.click());
  }, `${origin}/r/rv_2`);
  await page.waitForURL(`${origin}/r/rv_2`);
  assert.deepEqual(await app.evaluate(() => globalThis.links), [
    "https://example.org/test",
    "http://example.org/",
  ]);
  assert.deepEqual(await app.evaluate(() => globalThis.went), [`${origin}/r/rv_2`]);
  assert.equal(app.windows().length, 1);
  assert.equal(await owner(page), 200);

  // A browser has its own session. Cross-site GETs never raise a window.
  phase("browser pairing and handoff");
  await openTab();
  const headers = {
    "Sec-Fetch-Mode": "navigate",
    "Sec-Fetch-Site": "cross-site",
    "Sec-Fetch-Dest": "document",
  };
  assert.equal((await tab.request.get(review, { headers })).status(), 403);
  assert.equal(
    (await tab.request.get(review, { headers: { ...headers, "Sec-Fetch-User": "?1" } })).status(),
    200,
  );
  // The window would leave out what this address asks for.
  const kept = await tab.request.get(`${review}?stylesheet=off`, {
    headers: { ...headers, "Sec-Fetch-User": "?1" },
  });
  assert.match(await kept.text(), /id="root"/);
  assert.equal(
    (
      await fetch(`${origin}/owner/open_link`, {
        method: "POST",
        headers: { Origin: origin },
        body: JSON.stringify({ path: "/r/rv_3" }),
      })
    ).status,
    401,
  );
  await tab.goto(review, { waitUntil: "commit" });
  await tab.locator("#root > *").first().waitFor();
  assert.equal(page.url(), `${origin}/r/rv_2`);
  cli("open", "--browser", "rv_f");
  await pairBrowser();
  await tab.waitForURL(`${origin}/r/rv_f`);
  await tab.locator("#root > *").first().waitFor();
  assert.equal(page.url(), `${origin}/r/rv_2`);
  assert.equal(await owner(tab), 200);
  assert.equal(sessions().length, 2);
  await tab.goto(`data:text/html,<a href='${review}'>Review</a>`);
  await window.evaluate((w) => w.hide());
  const handoff = performance.now();
  await tab.getByText("Review").click();
  await tab.getByText(/Opened in the Review Master window/).waitFor();
  await page.waitForURL(review);
  await page.locator("#root > *").first().waitFor();
  t.diagnostic(
    `Chat link to visible client and tab acknowledgement ${(performance.now() - handoff).toFixed(0)} ms`,
  );
  assert.equal(await window.evaluate((w) => w.isVisible()), true);
  assert.equal(app.windows().length, 1);
  // A reload and going back stay in the tab. They start the reader in the same page, which
  // the browser has the place for.
  const arrives = async (type) => {
    await tab.locator("#root > *").first().waitFor();
    const was = await tab.evaluate(() => performance.getEntriesByType("navigation")[0].type);
    assert.equal(was, type);
  };
  await tab.reload();
  await arrives("reload");
  await tab.goBack();
  await tab.goForward();
  await arrives("back_forward");
  phase("desktop review");
  assert.doesNotMatch(readFileSync(join(data, "daemon.log"), "utf8"), /rvwt_|rvwb_/);
  const code = codeFixture(root, env, rvw);
  cli("open", code.review.review_id);
  if (probing) {
    // Opening the review navigates the window. Let it finish first.
    await page.waitForTimeout(3000);
    const runs = [await placementProbe(page, code.review, window, phase, "desktop")];
    // With the window closed, links open in the browser.
    cli("config", "set", "browser.open=true");
    await app.close();
    app = null;
    installMain(original);
    runs.push(await placementProbe(tab, code.review, undefined, phase, "browser", [1, 4, 6]));
    const failures = runs.flatMap((run) => run.failures);
    t.diagnostic(`placements checked: ${runs.map((run) => run.count).join(" + ")}`);
    for (const line of runs.flatMap((run) => run.setups)) t.diagnostic(`not run: ${line}`);
    for (const line of failures) t.diagnostic(`failed: ${line}`);
    assert.deepEqual(failures, []);
    return;
  }
  await page.clearPageErrors();
  await followNames(page);
  phase("desktop SCIP navigation");
  await attachedNavigation(page, code, cli, root);
  await visibleDestinations(page, code.review, phase, window);
  phase("desktop lists at the name");
  await listsAtTheName(page, code.review, window);
  phase("desktop second pane");
  await secondPane(page, root, env, rvw);
  phase("desktop closing letter");
  await closingLetter(page, code.review, window);
  await closesWhatIsPointedAt(page, code.review, window);
  phase("desktop pinned lists");
  await pinnedLists(page, code.review, window);
  assert.deepEqual(await page.pageErrors(), []);
  phase("installed reference");
  await bundledReferences(page, code, window);
  phase("skipped file");
  await skippedNames(page, code.review);
  await customProperties(page, code.review);
  phase("zoom with a filter or a source target");
  const oldSize = await window.evaluate((w) => w.getContentSize());
  // Closing a list after zooming must leave the command on its source
  // instead of the line behind the Close button.
  await window.evaluate((w) => w.setContentSize(1280, 440));
  await page.goto(code.review.items[0].url);
  await point(page, "obj.find", "find");
  await page.keyboard.press("g");
  const closeLocations = page.getByRole("button", { name: "Close locations" });
  await closeLocations.hover();
  // At 110% the list no longer covers the pointer. Let a frame lay that out.
  await zoom("=", 1.1);
  await page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
  );
  await zoom("-", 1);
  await page.keyboard.press("Escape");
  await closeLocations.waitFor({ state: "hidden" });
  await page.keyboard.press("c");
  const draft = page.locator(".blurb");
  await draft.locator("textarea").waitFor();
  assert.match(await draft.locator(".blurbTitle b").textContent(), /head line 6\b/);
  await page.keyboard.press("Escape");

  // Leaving the divider for a floating list must protect its source through
  // zoom. Leaving it for the side panel should keep the same cursor line.
  await window.evaluate((w) => w.setContentSize(1280, 800));
  for (const heading of [true, false]) {
    await page.goto(code.review.items[0].url);
    await setLayout(page, "Split");
    await page.locator(".code.split .row").first().waitFor();
    if (await page.locator(".code.wrap").count()) {
      await page.locator(".code").focus();
      await page.keyboard.press("y");
      await page.locator(".code:not(.wrap)").waitFor();
    }
    const [, pickY] = await point(page, "obj.pick", "pick");
    if (heading) {
      await page.keyboard.press("g");
      await page.locator(".locations .candidateRow").first().waitFor();
    }
    const handle = await page.locator(".splitTrack .divider").boundingBox();
    await page.mouse.move(handle.x + handle.width / 2, pickY);
    const destination = page.locator(heading ? ".locations .candidateHeading" : "aside");
    await destination.hover({ position: { x: 32, y: 8 } });
    await zoom("=", 1.1);
    await zoom("=", 1.25);
    if (heading) {
      await page.keyboard.press("Escape");
      await closeLocations.waitFor({ state: "hidden" });
    }
    await page.keyboard.press("c");
    await draft.locator("textarea").waitFor();
    assert.match(await draft.locator(".blurbTitle b").textContent(), /head line 7\b/);
    await page.keyboard.press("Escape");
    await zoom("0", 1);
  }

  // A keyboard step opens a new file. It remains a destination, including
  // when Forward restores the item before it has a saved scroll position.
  await window.evaluate((w) => w.setContentSize(1280, 840));
  await page.goto(code.review.items[2].url);
  const range = page.locator('.code[aria-label="range.ts"] .row').first();
  const late = page.locator('.code[aria-label="late.ts"] .row').first();
  await range.waitFor();
  await page.mouse.move(690, 420);
  await page.keyboard.press("j");
  await late.waitFor();
  for (const restore of [false, true]) {
    if (restore) {
      await page.keyboard.press("Alt+ArrowLeft");
      await range.waitFor();
      await page.keyboard.press("Alt+ArrowRight");
      await late.waitFor();
    }
    await zoom("=", 1.1);
    await page.keyboard.press("c");
    await draft.locator("textarea").waitFor();
    assert.match(await draft.locator(".blurbTitle b").textContent(), /head line 201\b/);
    await page.keyboard.press("Escape");
    await zoom("0", 1);
  }
  // The line before the destination wraps several times. Rebuilding row
  // heights on each zoom must keep the keyboard target above the mouse.
  await page.goto(code.review.items[2].url);
  await range.waitFor();
  const wrapped = page.locator('.code[aria-label="range.ts"]');
  if (!(await wrapped.evaluate((el) => el.classList.contains("wrap"))))
    await page.keyboard.press("y");
  await page.locator(".code.wrap").waitFor();
  const zoomAndLayout = async (key, scale) => {
    await zoom(key, scale);
    await page.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
    );
  };
  for (const maximum of [1.25, 5, 2]) {
    const compact = maximum > 1.25;
    if (compact) {
      // At extreme zoom the controls can take up the entire window.
      await window.evaluate((w) => w.setContentSize(960, 720));
      await page.waitForFunction(() => innerWidth <= 960);
    }
    await page.mouse.move(...(compact ? [660, 390] : [790, 450]));
    await page.keyboard.press("Home");
    await page.keyboard.press("Control+g");
    await page.getByLabel("Line number").fill("201");
    await page.keyboard.press("Enter");
    await wrapped.locator('.row.active[data-row="200"]').waitFor();
    await zoomAndLayout("=", 1.1);
    await zoomAndLayout("=", 1.25);
    if (compact) {
      for (const scale of [1.5, 1.75, 2, 2.5, 3, 4, 5]) {
        await zoomAndLayout("=", scale);
        if (scale === maximum) break;
      }
      if (maximum === 2) {
        // Leave the keyboard destination visible, partway through its wraps.
        await wrapped.evaluate((el) => {
          const row = el.querySelector('.row.active[data-row="200"]');
          el.scrollTop += row.getBoundingClientRect().top - el.getBoundingClientRect().top + 35;
        });
        await page.waitForFunction(() => {
          const el = document.querySelector('.code[aria-label="range.ts"]');
          const row = el.querySelector('.row.active[data-row="200"]')?.getBoundingClientRect();
          const top = el.getBoundingClientRect().top;
          return row && row.top < top - 30 && row.bottom > top;
        });
      }
      await zoomAndLayout("0", 1);
    }
    await page.keyboard.press("c");
    await draft.locator("textarea").waitFor();
    assert.match(await draft.locator(".blurbTitle b").textContent(), /head line 201\b/);
    await page.keyboard.press("Escape");
    if (!compact) await zoomAndLayout("0", 1);
  }
  await page.keyboard.press("y");
  await page.goto(code.review.items[4].url);
  const pane = page.locator('.code[aria-label="scroll.ts"]');
  await pane.locator(".row").first().waitFor();
  await page.keyboard.press("Shift+e");
  const include = page.getByLabel("Include", { exact: true });
  await include.fill("t");
  await zoom("+", 1.1);
  await page.waitForFunction(() => matchMedia("(max-width: 57rem)").matches);
  await page.keyboard.type("x");
  assert.equal(await include.inputValue(), "tx", "the filter should keep its focus across zoom");
  await include.fill("");
  await zoom("0", 1);
  await window.evaluate((w) => w.setContentSize(1280, 760));
  await page.waitForFunction(() => innerWidth >= 1200);
  await pane.focus();
  if (!(await pane.evaluate((el) => el.classList.contains("split"))))
    await page.keyboard.press("s");
  await page.locator(".code.split .row").first().waitFor();
  const divider = page.getByRole("separator", { name: "Left diff width" });
  const edge = await divider.boundingBox();
  const number = await pane.locator('[data-side="head"] .number').first().boundingBox();
  assert.ok(number.x >= edge.x + edge.width - 0.1, "the divider covered the head gutter");
  const y = Math.floor(edge.y + edge.height / 2);
  async function commentAfterZoom(x) {
    await zoom("=", 1.1);
    const expected = await page.evaluate(
      async ([x, y, initial]) => {
        await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
        const at = document.elementFromPoint(
          (x * initial) / devicePixelRatio,
          (y * initial) / devicePixelRatio,
        );
        const cell = at.closest("[data-side]");
        return { side: cell.dataset.side, line: cell.querySelector(".number").textContent };
      },
      [x, y, ratio],
    );
    assert.equal(expected.side, "base");
    await page.keyboard.press("c");
    await draft.locator("textarea").waitFor();
    assert.match(
      await draft.locator(".blurbTitle b").textContent(),
      new RegExp(`base line ${expected.line}\\b`),
      "wrong comment target after zoom",
    );
    await page.keyboard.press("Escape");
  }
  // Leave the pointer on the handle after a drag. Zoom exposes base code
  // without another pointer move.
  const grip = Math.round(edge.x + edge.width / 2);
  const gutter = Math.ceil(edge.x + edge.width) + 3;
  await page.mouse.move(gutter, y - 40);
  await pane.locator('.active[data-active="head"]').waitFor();
  await page.mouse.move(grip, y);
  await page.mouse.down();
  const moved = grip - Math.round((await pane.boundingBox()).width * 0.04);
  await page.mouse.move(moved, y, { steps: 4 });
  await page.mouse.up();
  await commentAfterZoom(moved);
  await zoom("0", 1);
  await divider.dblclick();
  await page.mouse.move(gutter, y);
  await pane.locator('.active[data-active="head"]').waitFor();
  await commentAfterZoom(gutter);
  // At 125% the sidebar covers the mouse. Returning to 150% may
  // send neither pointerenter nor pointermove. The comment must follow the cell.
  await zoom("=", 1.25);
  await zoom("=", 1.5);
  await page.waitForFunction(() => document.elementFromPoint(200, 280)?.closest(".code"));
  await page.mouse.move(200, 280);
  const underMouse = () =>
    page.evaluate(() => {
      const cell = document.elementFromPoint(200, 280)?.closest("[data-side]");
      return cell && [cell.dataset.side, cell.querySelector(".number").textContent];
    });
  const target = await underMouse();
  assert.equal(target?.[0], "base");
  await page.waitForFunction(() => document.elementFromPoint(200, 280)?.closest(".row.active"));
  const acrossSidebar = async () => {
    const active = () =>
      pane.locator(".row.active").evaluate((row) => [row.dataset.active, row.dataset.row]);
    const last = await active();
    // A modifier may reach the reader at the new scale before Chromium
    // dispatches the sidebar's media query change. Force that event order.
    await page.evaluate(() => {
      window.addEventListener(
        "resize",
        () => {
          document.dispatchEvent(
            new KeyboardEvent("keydown", { key: "Control", ctrlKey: true, bubbles: true }),
          );
        },
        { once: true },
      );
    });
    await zoom("-", 1.25);
    await page.waitForFunction(() => document.elementFromPoint(240, 336)?.closest("aside"));
    assert.deepEqual(
      await active(),
      last,
      "keep the last code target while the mouse is over Files",
    );
    await zoom("=", 1.5);
    await page.waitForFunction(() => document.elementFromPoint(200, 280)?.closest(".code"));
    assert.deepEqual(await underMouse(), target);
  };
  await acrossSidebar();
  await page.waitForFunction(() => document.elementFromPoint(200, 280)?.closest(".row.active"));
  await page.keyboard.press("c");
  await draft.locator("textarea").waitFor();
  assert.match(
    await draft.locator(".blurbTitle b").textContent(),
    new RegExp(`base line ${target[1]}\\b`),
  );
  await page.keyboard.press("Escape");
  // A mouse that moved from the head onto the sidebar did not leave
  // the viewer at the position where zoom will uncover the base.
  await zoom("-", 1.25);
  await page.waitForFunction(() => document.elementFromPoint(240, 336)?.closest("aside"));
  await page.mouse.move(720, 216);
  await pane.locator('.active[data-active="head"]').waitFor();
  await page.mouse.move(240, 336);
  await zoom("=", 1.5);
  await page.waitForFunction(() => document.elementFromPoint(200, 280)?.closest(".code"));
  assert.deepEqual(await underMouse(), target);
  await page.keyboard.press("c");
  await draft.locator("textarea").waitFor();
  assert.match(
    await draft.locator(".blurbTitle b").textContent(),
    new RegExp("base line " + target[1] + "\\b"),
    "stale head target when zoom reveals the base under a stationary mouse",
  );
  await page.keyboard.press("Escape");
  await pane.focus();
  await page.keyboard.press("Home");
  await acrossSidebar();
  assert.equal(await pane.locator(".row.active").getAttribute("data-row"), "0");
  // On first open no mouse movement over source has cleared the opening row.
  // Coming from the sidebar must still identify the newly uncovered cell.
  await zoom("-", 1.25);
  await page.goto(code.review.items[0].url);
  await page.locator('.code[aria-label="main.ts"] .row').first().waitFor();
  await page.goto(code.review.items[4].url);
  await pane.locator(".row").first().waitFor();
  await page.waitForFunction(() => document.elementFromPoint(240, 336)?.closest("aside"));
  await page.mouse.move(140, 300);
  await page.mouse.move(240, 336);
  await zoom("=", 1.5);
  await page.waitForFunction(() => document.elementFromPoint(200, 280)?.closest("[data-side]"));
  const firstCell = await underMouse();
  assert.ok(firstCell && Number(firstCell[1]) > 1);
  await page.keyboard.press("c");
  await draft.locator("textarea").waitFor();
  assert.match(
    await draft.locator(".blurbTitle b").textContent(),
    new RegExp(`${firstCell[0]} line ${firstCell[1]}\\b`),
    "first zoom over code retained the default opening row",
  );
  await page.keyboard.press("Escape");
  await zoom("0", 1);
  phase("zoom after changing layout or file");
  const zoomRoot = join(root, "zoom");
  mkdirSync(zoomRoot);
  const sample = fixture(zoomRoot, env, rvw);
  await window.evaluate((w) => w.setContentSize(1280, 840));
  await zoom("=", 1.1);
  await zoom("=", 1.25);
  // Change the width only, and wait until the page has it.
  const resize = async (width) => {
    await window.evaluate((w, width) => w.setContentSize(width, 840), width);
    await page.waitForFunction((width) => innerWidth === width, width);
  };
  await zoomComments(page, sample, zoom, resize);
  await zoom("0", 1);
  await page.goto(code.review.items[4].url);
  await pane.locator(".row").first().waitFor();
  sample.agent("withdraw", { review_id: sample.review.review_id });
  await window.evaluate((w, size) => w.setContentSize(...size), oldSize);
  phase("desktop opening context");
  const submission = fixture(root, env, rvw);
  await readingContext(page, code.repo, submission.agent, window);
  cli("open");
  await page.waitForURL(`${origin}/`);
  await page.locator("#root > *").first().waitFor();
  const registered = page.waitForResponse(
    (r) =>
      r.url().endsWith("/owner/viewer_state") &&
      r.ok() &&
      r.request().postDataJSON().context.file === submission.path,
  );
  const opening = submission.agent("context", { repo: join(root, "thread-test") });
  assert.equal(opening.opening, true);
  await registered;
  await page.locator(".source").filter({ hasText: "new value" }).waitFor();
  const shown = submission.agent("context", { repo: join(root, "thread-test") });
  assert.equal(shown.file, submission.path);
  assert.equal(shown.view, opening.view);
  assert.equal(shown.opening, false);
  cli("open", submission.review.review_id);
  await page.locator(".top h1").filter({ hasText: "Read labels" }).waitFor();
  await reviewSettings(page);
  // Resizing uncovers the window behind the page, in the colour that the cards lie on.
  cli("config", "set", "viewer.colors.background=#123456");
  const until = Date.now() + 5000;
  let behind;
  while (behind !== "#214160" && Date.now() < until)
    behind = await window.evaluate((w) => w.getBackgroundColor());
  assert.equal(behind, "#214160");
  cli("config", "unset", "viewer.colors.background");
  phase("desktop comment");
  await desktopComment(page);
  await openWhileTyping(page, cli, submission, join(root, "thread-test"), plain, reportPaint);
  phase("desktop actions");
  await viewerActions(page, root, env, rvw, submission, t);
  phase("desktop overlap");
  await desktopOverlap(page, root, env, rvw, submission);
  phase("installed file notes");
  const notes = noteReview(submission, code.repo);
  await fileNotes(page, notes, window);
  phase("desktop feedback before file selection");
  await initialFeedback(page, root, submission);
  await feedbackList(page, root, submission);
  await checkWindow();
  phase("installed diagrams");
  await diagrams(page, root, submission, window);
  phase("desktop stylesheet");
  await ownStylesheet(page, join(root, "restyled"), env, rvw, (...review) =>
    cli("open", "--without-stylesheet", ...review),
  );
  phase("desktop shortcuts");
  await shortcuts(page, tab, join(root, "pears"), env, rvw, window);
  phase("compact desktop title bar");
  const queued = submission.agent("submit", {
    repo: join(root, "thread-test"),
    head: "HEAD",
    title: "Fix queue",
    mode: "blocking",
    options: [
      { id: "ok", label: "Ship after accounting approval" },
      { id: "schedule", label: "Schedule for next sprint" },
      { id: "changes", label: "Request clarification" },
    ],
    items: [{ path: submission.path }],
  });
  await window.evaluate((w) => w.setContentSize(1100, 520));
  await page.goto(queued.items[0].url);
  const title = page.locator(".top h1");
  await title.filter({ hasText: "Fix queue" }).waitFor();
  // The title drags the window, which gets no tooltip. So the end of one that is cut does
  // not drag.
  const end = title.locator(".rest");
  await end.waitFor({ state: "hidden" });
  const rename = (to) =>
    submission.agent("amend", { review_id: queued.review_id, revision: 1, title: to });
  rename("Fix queue, ".repeat(20));
  await end.waitFor();
  const drags = (el) => el.evaluate((el) => getComputedStyle(el).getPropertyValue("app-region"));
  assert.deepEqual([await drags(title), await drags(end)], ["none", "no-drag"]);
  rename("Fix queue");
  await end.waitFor({ state: "hidden" });
  await window.evaluate((w) => w.setContentSize(600, 520));
  submission.agent("revise", {
    review_id: queued.review_id,
    head: "HEAD",
    notes: "Second pass",
  });
  const newer = news(page);
  await newer.waitFor();
  // A label that spills outside its button can activate a neighboring action.
  assert.ok(
    await newer.evaluate((el) => {
      const r = document.createRange();
      r.selectNodeContents(el);
      const text = r.getBoundingClientRect();
      const box = el.getBoundingClientRect();
      return text.left >= box.left - 1 && text.right <= box.right + 1;
    }),
  );
  const top = page.locator(".top");
  // On a single-row desktop header Undo must never intercept a click
  // intended for Settings or Summary, even beside a newer revision.
  await window.evaluate((w) => w.setContentSize(520, 520));
  await page.waitForFunction(() => innerWidth === 520);
  if (!mac) {
    const close = page.locator(".windowButtons button").first();
    assert.equal(await close.evaluate((node) => getComputedStyle(node).width), "32.5px");
  }
  await page.keyboard.press("r");
  await page.locator("dialog .option").first().click();
  await page.getByRole("button", { name: "Record response" }).click();
  const undoButton = top.locator(".hold button");
  await undoButton.waitFor();
  assert.ok(
    await top.evaluate((bar) => {
      bar.scrollLeft = bar.scrollWidth;
      return ["Settings", "Summary"].every((name) => {
        const button = bar.querySelector('[aria-label="' + name + '"]');
        const rect = button.getBoundingClientRect();
        return button.contains(
          document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2),
        );
      });
    }),
  );
  await undoButton.click();
  await undoButton.waitFor({ state: "hidden" });
  await window.evaluate((w) => w.setContentSize(916, 520));
  // On resize the content can reach 916px one frame before the macOS overlay
  // reports its new safe area. titleBar waits for both.
  await page.waitForFunction(() => innerWidth === 916);
  await titleBar(".top");
  await top.getByRole("button", { name: "Respond", exact: true }).waitFor();
  assert.ok(await top.evaluate((el) => el.scrollWidth <= el.clientWidth + 1));
  await window.evaluate((w) => w.setContentSize(600, 520));
  await window.evaluate((w) => w.webContents.setZoomFactor(2));
  await page.waitForFunction(() => innerWidth <= 310);
  // Only the content area is draggable, including when the action row scrolls.
  assert.ok(
    await top.evaluate((el) => {
      el.scrollLeft = el.scrollWidth;
      const style = getComputedStyle(el, "::before");
      return (
        el.scrollLeft > 0 &&
        style.position === "fixed" &&
        parseFloat(style.width) >= el.clientWidth - 1 &&
        getComputedStyle(el).getPropertyValue("app-region") !== "drag" &&
        style.getPropertyValue("app-region") === "drag" &&
        parseFloat(style.height) <= el.clientHeight + 1
      );
    }),
  );
  await newer.click();
  await newer.waitFor({ state: "hidden" });
  await window.evaluate((w) => w.webContents.setZoomFactor(1));
  // Tab backwards from search while the queue is tall. Its focused
  // buttons must stay in view, clear of the draggable title bar.
  await window.evaluate((w) => w.setContentSize(640, 520));
  await page.locator(".top .brand").click();
  const search = page.locator(".launcher input");
  await search.waitFor();
  await page
    .locator(".launcher .queue .entry")
    .first()
    .evaluate((row) => {
      // Fill just the disposable launcher without submitting more reviews.
      for (let i = 0; i < 20; i++) row.after(row.cloneNode(true));
    });
  await search.focus();
  let closers = 0;
  // The first stops can be the window buttons, the resolved reviews and the
  // repositories, with two buttons each.
  for (let i = 0; i < 40; i++) {
    await page.keyboard.press("Shift+Tab");
    if (!(await page.locator(".launcher .resolve:focus").count())) continue;
    closers++;
    assert.ok(
      await page.locator(".launcher .resolve:focus").evaluate((node) => {
        const bounds = node.getBoundingClientRect();
        const header = node.closest(".launcher").querySelector("header");
        return (
          header.getBoundingClientRect().top === 0 &&
          bounds.top >= header.getBoundingClientRect().bottom - 1 &&
          node.contains(
            document.elementFromPoint(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2),
          )
        );
      }),
    );
  }
  assert.ok(closers > 1);
  await page
    .locator(".launcher .queue")
    .evaluate((queue) => {
      const list = queue.parentElement;
      list.scrollTop = 200;
      return list.scrollTop;
    })
    .then((top) => assert.ok(top > 0));
  await titleBar(".launcher header");
  await window.evaluate((w) => {
    w.setContentSize(400, 520);
    w.webContents.setZoomFactor(2);
  });
  await page.waitForFunction(() => innerWidth <= 205);
  await search.fill("test");
  assert.ok(
    await search.evaluate((el) => {
      const css = getComputedStyle(el);
      return el.clientWidth - parseFloat(css.paddingLeft) - parseFloat(css.paddingRight) >= 50;
    }),
  );
  await titleBar(".launcher header");
  await page.locator(".launcher header button").first().click();
  await search.waitFor({ state: "hidden" });
  await window.evaluate((w) => w.webContents.setZoomFactor(1));
  submission.agent("withdraw", { review_id: queued.review_id });
  // The inactive review status occupies the same slot as a delivered answer.
  const resultLabel = top.locator(".response");
  await resultLabel.waitFor();
  // Font metrics vary by platform. Exercise a status wider than the
  // minimum space reserved for a short answer.
  await resultLabel.evaluate((node) => {
    node.style.letterSpacing = "0.1em";
  });
  assert.ok(
    await resultLabel.evaluate(
      (node) => node.clientWidth > 0 && node.clientWidth >= node.scrollWidth,
    ),
  );
  // It hangs over the right edge. The next one has its size and is in view.
  const { workArea } = await app.evaluate(({ screen }) => screen.getPrimaryDisplay());
  const right = workArea.x + workArea.width;
  const size = { y: 50, width: 900, height: 500 };
  await window.evaluate((w, bounds) => w.setBounds(bounds), { x: right - 500, ...size });
  const left = { x: right - 900, ...size };
  const read = join(root, "read");
  mkdirSync(read);
  writeFileSync(join(read, "long.txt"), numbered(1, 400));
  assert.match(cli(read), /window/);
  await source("Line 1 ");
  await page.locator(".code").evaluate((el) => {
    el.scrollTop = 199 * Number.parseFloat(getComputedStyle(el).lineHeight);
  });
  await page.locator(".source").filter({ hasText: "Line 200 " }).waitFor();
  await app.close();
  app = null;
  writeFileSync(join(read, "long.txt"), numbered(-30, 400));

  installMain(original);
  const relaunch = async (extra) => {
    const page = await launch(false, extra);
    return { app, page };
  };
  await updatedWhileOpen(phase, relaunch, { root, env, rvw, data, origin, folder: plain, left });
  app = null;
  phase("browser review");
  cli("config", "set", "browser.open=true");
  // With the window closed and the setting on, the link and the CLI work in the browser alone.
  await tab.clearPageErrors();
  await clickedNames(tab, code.review);
  await tab.goto(code.review.items[0].url);
  await mouseNames(tab);
  await tab.reload();
  await followNames(tab);
  phase("browser SCIP navigation");
  await attachedNavigation(tab, code, cli, root);
  phase("browser exploration navigation");
  await followExploration(tab, code);
  phase("browser reference");
  await bundledReferences(tab, code);
  phase("browser startup documentation");
  await startupDocumentation(tab, code.review);
  await visibleDestinations(tab, code.review, phase);
  phase("browser lists at the name");
  await listsAtTheName(tab, code.review);
  phase("browser second pane");
  await secondPane(tab, root, env, rvw, true);
  phase("browser pinned lists");
  await pinnedLists(tab, code.review);
  phase("browser late answers");
  await lateAnswers(tab, code.review);
  assert.deepEqual(await tab.pageErrors(), []);
  phase("browser reading-list placement");
  await readingContext(tab, code.repo, submission.agent);
  phase("browser file notes");
  await fileNotes(tab, notes);
  submission.agent("withdraw", { review_id: notes.review_id });
  code.withdraw();
  const before = sessions().length;
  phase("desktop relaunch and revocation");
  cli("config", "set", "browser.open=false");
  env.RVW_PORT = "invalid"; // a running daemon's reported origin is authoritative
  // Only the first zoom keys come from this file.
  rmSync(join(resources, "app/shortcuts.json"));
  installMain(original);
  // A screen can be gone by the next start.
  const away = { path: "/", bounds: { x: 90000, y: 50, width: 900, height: 700 } };
  writeFileSync(join(data, "desktop/window.json"), JSON.stringify(away));
  const reopened = await launch();
  assert.equal(reopened.url(), `${origin}/`);
  // It opens as a new one, on the screen. macOS makes that no wider than the screen.
  const fresh = await place(app);
  const { bounds: whole } = await app.evaluate(({ screen }) => screen.getPrimaryDisplay());
  assert.notDeepEqual([fresh.width, fresh.height], [away.bounds.width, away.bounds.height]);
  assert.ok(
    fresh.x < whole.x + whole.width && fresh.x + fresh.width > whole.x,
    `a window at ${JSON.stringify(fresh)} on a screen of ${JSON.stringify(whole)}`,
  );
  assert.equal(sessions().length, before);
  assert.equal(await owner(reopened), 200);
  cli("sessions", "revoke", String(id));
  assert.equal(await owner(reopened), 401);
  assert.equal(await owner(tab), 200);
  await app.close();
  app = null;
  assert.deepEqual(outside, [], "the app connected to other machines");
  env.RVW_PORT = "0";
  phase("app started by a command");
  installMain(
    `for (const [name, value] of [["password-store", "basic"], ["use-mock-keychain"]])
       require("electron").app.commandLine.appendSwitch(name, value);
     ${original}`,
  );
  const took = await startedByCommand(root, env, rvw);
  t.diagnostic(`Command to the page in an app that it starts ${took.toFixed(0)} ms`);
  phase("desktop refused start");
  await refusedStart(t, root, env, executablePath, (rvw) =>
    installMain(
      `require("electron").dialog.showErrorBox = (...box) => console.log(JSON.stringify(box));
       (${troublePage})(process.env.RVW_TEST_PAGE);
       ${original.replace('join(process.resourcesPath, "rvw")', JSON.stringify(rvw))}`,
    ),
  );
}

// No window has been open here and the setting is on, so links and the command use the browser alone.
async function reviewsInBrowser(
  t,
  phase,
  { root, env, rvw, cli, browser, openBrowser, tab, pairBrowser },
) {
  const submission = fixture(root, env, rvw);
  phase("resize reader panes");
  await resizePanes(tab, submission.review, (...args) => cli("config", ...args));
  await browserSelections(tab, submission, phase);
  phase("browser comments");
  await browserComments(tab, submission);
  await previousRevisionPush(tab, root, env, rvw, submission);
  await noteFromAnotherComparison(tab, join(root, "thread-test"), submission);
  phase("browser actions");
  cli(join(root, "thread-test"));
  await pairBrowser();
  await tab.waitForURL((url) => url.hash.startsWith("#explore="));
  await viewerActions(tab, root, env, rvw, submission, t, true);
  phase("browser windows");
  await viewerWindows(browser, tab, root, env, rvw, submission, phase);
  phase("browser opening show");
  await openingShow(browser, root, env, rvw, submission);
  phase("browser link");
  const browserStart = performance.now();
  const review = new URL("/r/rv_ab/Follow_Stock-Order_42", tab.url()).href;
  await tab.goto(review);
  await tab.locator("#root > *").first().waitFor();
  t.diagnostic(
    `Browser-only link to visible client ${(performance.now() - browserStart).toFixed(0)} ms`,
  );
  assert.equal(tab.url(), review);
  phase("browser directory");
  await checkHandoff(t, tab, null, async () => {
    cli(".");
    await pairBrowser();
    await tab.waitForURL((url) => url.hash.startsWith("#explore="));
    await tab.locator(".source").filter({ hasText: "Plain directory" }).waitFor();
  });
  assert.doesNotMatch(await tab.locator(".messages").textContent(), /needs a Git working tree/);
  const nothing = join(root, "nothing");
  mkdirSync(nothing);
  await tab.keyboard.press("Shift+l");
  await tab.locator(".launcher input").fill(nothing);
  await tab.keyboard.press("Enter");
  await tab.getByText("This folder has no files to show.", { exact: true }).waitFor();
  phase("exploration");
  await exploration(tab, root, env, rvw, pairBrowser, submission, phase);
  phase("late colours");
  await lateColours(tab, root, env, rvw, pairBrowser);
  phase("keeping the place");
  await keepsThePlace(tab, root, env, rvw);
  phase("Markdown pages");
  await markdownPages(tab, root, env, rvw);
  phase("filtered files");
  await filteredFiles(tab, root, env, rvw, pairBrowser);
  await largeExplorer(tab, root, env, rvw, pairBrowser);
  await firstFile(tab, root, env, rvw, pairBrowser);
  phase("index after a commit");
  await indexAfterCommit(tab, root, env, rvw, pairBrowser);
  phase("viewer comparison");
  await viewerComparison(tab, root, env, rvw, submission);
  phase("checked ranges");
  await checkedRanges(tab, root, env, rvw, submission);
  phase("layouts while loading");
  await layoutsWhileLoading(tab, root, env, rvw, submission);
  phase("pages brought back");
  await pagesBroughtBack(openBrowser, root, env, rvw, submission);
  phase("range ticks");
  await rangeTicks(browser, tab, root, env, rvw, submission, phase);
  submission.agent("withdraw", { review_id: submission.review.review_id });
  phase("browser feedback before file selection");
  await initialFeedback(tab, root, submission);
  await feedbackList(tab, root, submission);
  await whoHasIt(tab, submission);
  await awayDrafts(tab, root, submission);
  phase("published discussions");
  await publishedDiscussions(tab, root, env, rvw, pairBrowser, submission);
  phase("browser diagrams");
  // The desktop window has shown that a return keeps the place.
  await diagrams(tab, root, submission);
  phase("browser behaviour settings");
  await behaviourSettings(tab, root, env, rvw);
  phase("browser stylesheet");
  await ownStylesheet(tab, join(root, "styles"), env, rvw, async (...review) => {
    cli("open", "--without-stylesheet", ...review);
    await pairBrowser();
  });
  phase("browser reading a review");
  await readReview(tab, root, env, rvw);
  phase("browser controls and motion");
  await controlsAndMotion(tab, root, env, rvw);
  phase("client");
  await exerciseClient(tab, rvw, root, env, phase);
}

// Runs in the page before its own code, and marks its first text once it is painted.
function reportPaint() {
  new MutationObserver(() => {
    const text = document.querySelector(".source, .launcher .queue h2");
    // Text is reported for its block: the ink, or its box when wrapped.
    for (const el of [text, text?.querySelector(".ink")])
      el?.setAttribute("elementtiming", "handoff");
  }).observe(document, { childList: true, subtree: true });
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) {
      if (entry.identifier === "handoff" && entry.renderTime > 0) {
        entry.element?.setAttribute("data-presented", "");
      }
    }
  }).observe({ type: "element" });
}

// Only instrument the disposable startup document. A row stream can be
// cancelled after its first record has already been decoded and painted.
function traceStartup() {
  if (!location.hash.startsWith("#explore=")) return;
  // Forward just the first occurrence of each fixed milestone. The test
  // process can still report the last one if the page stops responding.
  const sent = new Set();
  function mark(stage) {
    if (sent.has(stage)) return;
    sent.add(stage);
    performance.mark(stage);
    console.debug(`handoff:${stage}`);
  }
  mark("startup");
  const replace = Element.prototype.replaceChildren;
  Element.prototype.replaceChildren = function (...nodes) {
    const result = replace.apply(this, nodes);
    if (nodes[0]?.classList?.contains("block")) mark("mount");
    return result;
  };
  const context = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (...args) {
    // The overview asks for a context after measuring the rail.
    mark(this.classList.contains("findMarks") ? "emptyFind" : "overview");
    return context.apply(this, args);
  };
  const insert = Node.prototype.insertBefore;
  Node.prototype.insertBefore = function (...args) {
    const result = insert.apply(this, args);
    if (this.classList?.contains("block")) mark("inserted");
    return result;
  };
  const decoded = (value) => {
    if (value?.path === "example.txt" && value.rows?.[0]?.head?.text === "Plain directory") {
      mark("decoded");
    }
    return value;
  };
  // The client can read a JSON reply or parse individual stream records.
  const json = Response.prototype.json;
  Response.prototype.json = function (...args) {
    const result = json.apply(this, args);
    result.then(decoded, () => {});
    return result;
  };
  const parse = JSON.parse;
  JSON.parse = (...args) => decoded(parse(...args));

  const observer = new MutationObserver(() => {
    const source = document.querySelector(".source");
    if (source?.textContent !== "Plain directory") return;
    mark("source");
    Element.prototype.replaceChildren = replace;
    HTMLCanvasElement.prototype.getContext = context;
    Node.prototype.insertBefore = insert;
    for (const el of [source, source.querySelector(".ink")])
      el?.setAttribute("elementtiming", "startup");
    observer.disconnect();
  });
  observer.observe(document, { childList: true, characterData: true, subtree: true });
  if (!PerformanceObserver.supportedEntryTypes.includes("element")) return;
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) {
      if (entry.identifier === "startup" && entry.renderTime > 0) {
        performance.mark("presented", { startTime: entry.renderTime });
      }
    }
  }).observe({ type: "element" });
  performance.mark("observing");
}

function nativeState(window) {
  return window.evaluate((w) => ({
    visible: w.isVisible(),
    focused: w.isFocused(),
    contentsFocused: w.webContents.isFocused(),
  }));
}

async function checkHandoff(t, page, window, run) {
  const state = { documents: 0, exploration: {}, rows: {} };
  const count = (request, event) => {
    const url = request.url();
    const counts = url.endsWith("/owner/get_exploration")
      ? state.exploration
      : url.endsWith("/owner/file_rows") && state.rows;
    if (counts) counts[event] = (counts[event] ?? 0) + 1;
  };
  const listeners = {
    console: (message) => {
      if (message.type() !== "debug") return;
      const stage = /^handoff:(startup|decoded|mount|overview|inserted|emptyFind|source)$/.exec(
        message.text(),
      )?.[1];
      if (stage) {
        state.stages ??= {};
        state.stages[stage] ??= elapsed();
      }
    },
    request: (request) => {
      if (request.isNavigationRequest()) {
        const url = new URL(request.url());
        if (url.pathname === "/") {
          state.documents++;
          // The client can remove this query before we inspect the page.
          state.lastDocumentWithQuery = url.searchParams.has("view");
        }
      }
      count(request, "started");
    },
    requestfinished: (request) => count(request, "finished"),
    requestfailed: (request) => count(request, "failed"),
    response: (response) => {
      if (!response.ok()) count(response.request(), "nonSuccess");
    },
  };
  for (const [event, listener] of Object.entries(listeners)) page.on(event, listener);
  const started = Date.now();
  const elapsed = () => Date.now() - started;
  try {
    await run(state, elapsed);
  } catch (error) {
    // Either process may be stuck. Report what is available without logging
    // URLs, page text, arbitrary keys or Playwright's locator call log.
    state.failureMs = elapsed();
    state.exploreFragment = new URL(page.url()).hash.startsWith("#explore=");
    state.pages = page.context().pages().length;
    const report = async (name, probe) => {
      state[name] = "unavailable";
      state[name] = await probe.catch(() => "unavailable");
    };
    await Promise.race([
      Promise.all([
        window && report("native", nativeState(window)),
        report(
          "client",
          page.evaluate((start) => {
            const mark = (name) => performance.getEntriesByName(name, "mark")[0];
            // null means the observer ran but saw no such milestone.
            const elapsed = (name) => {
              const entry = mark(name);
              return entry ? Math.round(performance.timeOrigin + entry.startTime - start) : null;
            };
            return {
              startup: mark("startup")
                ? {
                    navigationMs: Math.round(performance.timeOrigin - start),
                    decodedMs: elapsed("decoded"),
                    sourceMs: elapsed("source"),
                    presentedMs: mark("observing") ? elapsed("presented") : "unavailable",
                  }
                : "unavailable",
              exploring: location.hash.startsWith("#explore="),
              loaded: document.readyState === "complete",
              paints: performance.getEntriesByType("paint").length,
              visible: document.visibilityState === "visible",
              focused: document.hasFocus(),
              queue: !!document.querySelector(".launcher .queue"),
              workspace: !!document.querySelector(".workspace"),
              messages: document.querySelectorAll(".messages > *").length,
              sources: document.querySelectorAll(".source").length,
              expectedSource: document.querySelector(".source")?.textContent === "Plain directory",
              presented: !!document.querySelector("[data-presented]"),
            };
          }, started),
        ),
      ]),
      new Promise((resolve) => setTimeout(resolve, 500).unref()),
    ]);
    t.diagnostic(`Handoff ${JSON.stringify(state)}`);
    throw new Error(error.name === "TimeoutError" ? "Handoff timed out" : "Handoff failed");
  } finally {
    for (const [event, listener] of Object.entries(listeners)) page.off(event, listener);
  }
}
