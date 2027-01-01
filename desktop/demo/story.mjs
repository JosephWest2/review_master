// The demo film. "make demo" builds the app and runs this. The steps below are the story, in
// order. film.mjs is what records them, and shop/ is the example: its main branch, the
// agent's change ("retry") and what the agent sends after the comment ("fix").
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { installation } from "../installation.mjs";
import { nameBox } from "../navigation.mjs";
import { news } from "../responses.mjs";
import { openFilm } from "./film.mjs";

const rehearse = !!process.env.REHEARSE;
const rvw = resolve("target/release/rvw");
const out = {
  film: resolve("target/demo/review-master.mp4"),
  // This and the stills are in the README, which keeps them small.
  readme: { path: resolve("docs/demo/film.webp"), width: 900, fps: 8, moving: 0.15, still: 0.7 },
};

const retry = {
  title: "Retry slow payments",
  why: "About 1 in 200 orders is lost because the payment provider answers too late. The customer sees an error and has to start again.",
  summary: "Checkout now tries a payment up to three times before it gives up.",
  items: [
    {
      id: "checkout",
      section: "The change",
      path: "src/checkout.ts",
      lines: [[7, 9]],
      note: "**The payment now goes through `withRetry`.** One slow answer used to end the whole order. A timeout is now tried again, and everything after the payment is as before.",
    },
    {
      id: "retry",
      section: "The change",
      path: "src/retry.ts",
      lines: [[6, 16]],
      note: "**Up to three tries, with a longer pause each time.** Only a timeout is tried again. A card that is refused fails at once, as it would only be refused again.",
    },
    {
      id: "test",
      section: "Proof",
      path: "test/checkout.test.ts",
      lines: [[15, 19]],
      note: "**One timeout, then a payment that works.** The order goes through.",
    },
  ],
};
const question =
  "Does every retry get a new key here? If the first charge went through and only the answer was late, the customer pays twice.";
const answer =
  "Yes, that is a real bug. Every try now sends the order's id as its key, so the money is taken once. I added a test for it.";
const fix = {
  notes:
    "**A retry can no longer charge twice.** The key is the order's id, not a new one each time.",
  items: [
    {
      id: "key",
      section: "Since your comment",
      path: "src/payments.ts",
      lines: [[13, 19]],
      note: "**One key per order.** Every try now sends the order's id, so the provider takes the money once.",
    },
    {
      id: "twice",
      section: "Since your comment",
      path: "test/checkout.test.ts",
      lines: [[21, 29]],
      note: "**The case you found.** The first answer is lost, and the second request must be the same as the first. It fails with the old code.",
    },
    ...retry.items.filter(({ id }) => id !== "test"),
  ],
};

const { root, env } = installation();
const repo = join(root, "lantern-books");
Object.assign(env, { RVW_SESSION: "slow-payments", GIT_CONFIG_NOSYSTEM: "1" });
// In a session of its own, a command ends as it should when a terminal stops this one.
const options = { cwd: repo, env, encoding: "utf8", stdio: "pipe", detached: true };
const run = (command, args, input) => execFileSync(command, args, { ...options, input });
const agent = (operation, body) =>
  JSON.parse(run(rvw, [operation, "--json", "--input", "-"], JSON.stringify(body)));

// Copies a version of the shop into the repository and commits it, always at the same time.
let day = 1;
function commit(version, message) {
  cpSync(fileURLToPath(new URL(`shop/${version}`, import.meta.url)), repo, { recursive: true });
  const date = `2026-06-0${day++}T09:00:00Z`;
  run("git", ["add", "."]);
  execFileSync(
    "git",
    ["-c", "user.name=Example", "-c", "user.email=agent@example.com", "commit", "-qm", message],
    { ...options, env: { ...env, GIT_AUTHOR_DATE: date, GIT_COMMITTER_DATE: date } },
  );
}

const story = (film) => {
  const { page } = film;
  const find = (selector) => page.locator(selector);
  const line = (text, pane = "main") => find(`${pane} .code .source`).filter({ hasText: text });
  const name =
    (text, name, pane = "#source") =>
    async () => {
      const { left, right, top, bottom } = await nameBox(find(pane), text, name, "head");
      return { x: left, y: top, width: right - left, height: bottom - top };
    };
  const second = ".secondPane";
  let review;
  return {
    Title: async () => {
      await film.card("<h1>Your agent writes the code.<br>You still decide.</h1>", 2300);
    },
    "The agent submits its change": async () => {
      film.say("Your agent is done: slow payments are now tried again.");
      await film.hold(1100);
      const body = { repo, base: "main", head: "retry-payments", mode: "blocking", ...retry };
      review = agent("submit", body).review_id;
      const notice = find(".messages > div").filter({ hasText: retry.title });
      await film.until(notice);
      await film.hold(700);
      await film.click(notice.getByRole("button", { name: "Open", exact: true }), 900);
      await film.until(find(".summary"));
    },
    "The summary says why": async () => {
      film.say("You start with why it is needed.");
      await film.look(find(".summary"), 1.5);
      await film.hold(4300);
    },
    "The first note": async () => {
      film.say("Then the places that matter, in order, each with a note.");
      await film.look(find(".reading"), 1.9);
      await film.hold(1700);
      await film.click(find('.item[data-item="checkout"] .itemLink'), 700);
      await film.until(find(".note"));
      await film.still("reading-list");
      await film.look(find(".note"), 1.5);
      await film.hold(2900);
    },
    "What charge is": async () => {
      film.say("Point at a name to see what it is.");
      await film.move(name("withRetry(() => charge(order));", "charge"), 900);
      await film.until(find(".signature"));
      await film.look(find(".signature"), 1.6, 700);
      await film.hold(2600);
    },
    "The code behind it": async () => {
      film.say("<kbd>v</kbd> opens the code behind it.");
      await film.press("v");
      await film.until(line("randomUUID(),", second));
      await film.look(undefined, 1, 700);
      await film.hold(900);
      await film.look(name("key: randomUUID(),", "randomUUID", second), 1.9);
      film.say("A new key for every try? Then a customer could pay twice.");
      await film.move(name("key: randomUUID(),", "randomUUID", second), 800, { x: 1.4, y: 0.7 });
      await film.hold(2400);
    },
    "A comment on the line": async () => {
      film.say("Ask right there, on the line.");
      await film.press("c");
      const field = find(".blurb textarea");
      await film.until(field);
      await film.look(find(".blurb"), 1.6, 600);
      await film.type(question);
      await film.hold(900);
      await film.press("Control+Enter");
      await film.look(find(second), 1.3, 700);
    },
    "The agent answers": async () => {
      film.say("The agent answers in the same place.");
      const { threads } = agent("list", { repo, open_threads: true });
      agent("reply", { thread_id: threads[0].id, body: answer, state: "addressed" });
      const mark = find(`${second} .code .marker.answered`);
      await film.until(mark);
      await film.click(mark, 700);
      await film.until(find(".reply").filter({ hasText: "real bug" }));
      await film.still("answer");
      await film.look(find(".blurb"), 1.6, 700);
      await film.hold(3000);
      await film.press("Escape");
    },
    "The agent sends a fix": async () => {
      film.say("And it sends the fix.");
      run("git", ["switch", "-q", "retry-payments"]);
      commit("fix", "Use one payment key per order");
      agent("revise", { review_id: review, head: "retry-payments", ...fix });
      await film.until(news(page));
      await film.look(undefined, 1, 700);
      await film.click(find(second).getByRole("button", { name: /Close/ }), 600);
      await film.click(news(page), 900);
      await film.until(find(".summary"));
      await film.look(find(".revisions"), 1.5, 700);
      await film.hold(1300);
    },
    "What changed since": async () => {
      film.say("You see only what changed since you looked.");
      const since = find(".summary").getByText("What changed since revision 1", { exact: true });
      await film.click(since, 700);
      await film.until(line("key: order.id,"));
      await film.still("changes");
      await film.look(name("key: order.id,", "order"), 1.7);
      await film.hold(2200);
    },
    "The rest of the list": async () => {
      film.say("<kbd>x</kbd> checks off what you have read.");
      await film.click(find('.item[data-item="key"] .itemLink'), 700);
      await film.until(find(".note").getByText("One key per order."));
      await film.look(find(".reading"), 1.35, 700);
      let read = 0;
      const check = async () => {
        await film.press("x");
        await film.until(find(".progress").getByText(`${++read}/${fix.items.length} read`));
      };
      await film.hold(500);
      await check();
      await film.hold(400);
      film.say("The new test loses the first answer. The customer pays once.");
      // The whole width of the code, down to the last line of the test.
      const pane = await find("main").boundingBox();
      const across = (y) => film.look(() => ({ ...pane, y, height: 0 }), 1.35, 700);
      await across((await name("expect(second).toEqual(first);", "toEqual")()).y);
      await film.hold(3400);
      film.say("<kbd>x</kbd> checks off what you have read.");
      // They have read the change before, and not yet how it tries again.
      await check();
      await across(0);
      await film.hold(200);
      await check();
      await film.hold(2600);
      await check();
    },
    "The answer": async () => {
      film.say("Then you decide, and the agent goes on.");
      await film.look(undefined, 1, 600);
      await film.click(find(".top .respond"), 700);
      const dialog = find("dialog[open]");
      await film.until(dialog);
      await film.look(dialog, 1.4, 700);
      await film.click(dialog.locator(".option").filter({ hasText: "Approve" }), 600);
      await film.click(dialog.locator("textarea"), 500);
      await film.type("Good fix. Ship it.");
      await film.hold(400);
      await film.click(dialog.getByRole("button", { name: /Record response/ }), 600);
      await film.look(undefined, 1, 700);
      await film.hold(900);
    },
    End: async () => {
      await film.card(
        "<h1>Review Master</h1><p>Runs on your machine. Works with the coding agent you have.</p><small>github.com/JosephWest2/review_master</small>",
        3000,
      );
    },
  };
};

// Runs however this ends: at the end, after an error or when it is stopped.
function clean() {
  try {
    execFileSync(rvw, ["stop"], { ...options, cwd: root, timeout: 10_000 });
  } catch (error) {
    console.error(`The daemon may still run: ${error.message.split("\n")[0]}`);
    process.exitCode ||= 1;
  } finally {
    rmSync(root, { recursive: true, force: true, maxRetries: 5 });
  }
}
process.on("exit", clean);
for (const [signal, number] of [
  ["SIGHUP", 1],
  ["SIGINT", 2],
  ["SIGTERM", 15],
])
  process.on(signal, () => {
    console.error("\nThe demo was stopped. No film was written.");
    // Playwright ends Chrome on exit. This comes after that.
    process.off("exit", clean).on("exit", clean);
    process.exit(128 + number);
  });

let film;
let step = "Prepare the example";
try {
  mkdirSync(repo);
  run("git", ["init", "-q", "-b", "main"]);
  commit("main", "Take payments at checkout");
  run("git", ["switch", "-qc", "retry-payments"]);
  commit("retry", "Retry slow payments");
  run("git", ["switch", "-q", "main"]);
  // Without fades, which Chrome runs by its own clock.
  run(rvw, [
    ...["config", "set", "index.build=never", "browser.open=true", "viewer.motion=None"],
    ...["viewer.interface_scale=110", "viewer.code_scale=110"],
  ]);
  // Playwright keeps Chrome's profile there.
  process.env.TMPDIR = root;
  film = await openFilm(env, { rehearse });
  run(rvw, [join(repo, "src/checkout.ts"), "--browser"]);
  const link = readFileSync(join(env.HOME, "launch"), "utf8");
  await film.page.goto(pathToFileURL(link).href, { waitUntil: "commit" });
  await film.page.waitForURL("**/#explore=*");
  await film.until(film.page.locator(".code .source").first());
  await film.prepare();
  for (const [name, act] of Object.entries(story(film))) {
    step = name;
    await act();
    film.check();
    console.log(`${film.seconds().toFixed(1).padStart(5)} s  ${name}`);
  }
  if (rehearse) console.log("The story still fits the app. No film was written.");
  else {
    step = "Write the files";
    await film.write(out);
    for (const path of [out.film, out.readme.path])
      console.log(`${(statSync(path).size / 1e6).toFixed(1).padStart(5)} MB ${relative("", path)}`);
  }
} catch (error) {
  const path = join(dirname(out.film), "stopped.png");
  mkdirSync(dirname(path), { recursive: true });
  const seen = await film?.page.screenshot({ path }).catch(() => {});
  // What it waited for, or what rvw answered. The rest of a message is long.
  const [first, ...rest] = error.message.split("\n");
  const why = [first, rest.find((line) => line.includes("waiting for"))?.trim(), error.stdout];
  // GitHub shows a line that begins so on the page of the run.
  const mark = process.env.GITHUB_ACTIONS ? "::error::" : "";
  console.error(`\n${mark}The demo stopped at "${step}". No film was written.`);
  console.error(why.filter(Boolean).join("\n"));
  if (seen) console.error(`${path} shows the window at that moment.`);
  process.exitCode = 1;
}
await film?.close();
