// Films one workflow: "node desktop/demo/make.mjs review" follows the steps in review.mjs and
// writes docs/demo/review.webp. "make demo" builds the app and films all of them.
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { installation } from "../installation.mjs";
import { openFilm } from "./film.mjs";

const [, , name] = process.argv;
const { default: workflow } = await import(`./${name}.mjs`);
const rehearse = !!process.env.REHEARSE;
const rvw = resolve("target/release/rvw");
const out = resolve(`docs/demo/${name}.webp`);

const { root, env } = installation();
Object.assign(env, {
  RVW_SESSION: workflow.agent,
  GIT_CONFIG_NOSYSTEM: "1",
  GIT_AUTHOR_DATE: "2026-06-03T09:00:00Z",
  GIT_COMMITTER_DATE: "2026-06-03T09:00:00Z",
});
const repo = join(root, workflow.repository);
// In a session of its own, a command ends as it should when a terminal stops this one.
const options = { cwd: repo, env, encoding: "utf8", stdio: "pipe", detached: true };
const run = (command, args, input) => execFileSync(command, args, { ...options, input });
const who = ["-c", "user.name=Example", "-c", "user.email=agent@example.com"];
const tools = {
  repo,
  git: (...args) => run("git", [...who, ...args]),
  // Puts files into the repository and commits them.
  commit(from, message, filter) {
    cpSync(from, repo, { recursive: true, filter });
    tools.git("add", ".");
    tools.git("commit", "-qm", message);
  },
  // What an agent does, by the command line.
  agent: (operation, body) =>
    JSON.parse(run(rvw, [...operation.split(" "), "--input", "-", "--json"], JSON.stringify(body))),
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

async function record(link) {
  await film.page.goto(pathToFileURL(link).href, { waitUntil: "commit" });
  await film.page.waitForURL("**/#explore=*");
  await film.until(film.page.locator("main").getByText(workflow.opens).first());
  await film.prepare();
  for (const [name, act] of Object.entries(workflow.steps(film, tools))) {
    step = name;
    await act();
    film.check();
    console.log(`${film.seconds().toFixed(1).padStart(5)} s  ${name}`);
  }
}

let film;
let step = "Prepare the repository";
try {
  mkdirSync(repo);
  tools.git("init", "-q", "-b", "main");
  const open = workflow.prepare(tools);
  // Without fades, which Chrome runs by its own clock.
  run(rvw, ["config", "set", "index.build=never", "browser.open=true", "viewer.motion=None"]);
  // Playwright keeps Chrome's profile there.
  process.env.TMPDIR = root;
  film = await openFilm(env, { rehearse });
  run(rvw, [join(repo, open), "--browser"]);
  const link = readFileSync(join(env.HOME, "launch"), "utf8");
  await Promise.race([record(link), film.hung]);
  if (rehearse) console.log(`The steps of ${name}.mjs still fit the app. No film was written.`);
  else {
    const file = film.file();
    writeFileSync(out, file);
    console.log(`${(file.length / 1e6).toFixed(1).padStart(5)} MB docs/demo/${name}.webp`);
  }
} catch (error) {
  const path = resolve("target/demo-stopped.png");
  const seen = await film?.page.screenshot({ path }).catch(() => {});
  // What it waited for, or what rvw answered. The rest of a message is long.
  const [first, ...rest] = error.message.split("\n");
  const why = [first, rest.find((line) => line.includes("waiting for"))?.trim(), error.stdout];
  // GitHub shows a line that begins so on the page of the run.
  const mark = process.env.GITHUB_ACTIONS ? "::error::" : "";
  console.error(`\n${mark}The demo ${name} stopped at "${step}". No film was written.`);
  console.error(why.filter(Boolean).join("\n"));
  if (seen) console.error(`${path} shows the window at that moment.`);
  process.exitCode = 1;
}
await film?.close();
