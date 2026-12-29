import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout } from "node:timers/promises";
import { isDeepStrictEqual } from "node:util";

export const mac = process.platform === "darwin";
export const flags = ["--password-store=basic", "--use-mock-keychain"];
if (!mac) flags.push("--ozone-platform=x11");

// Both test suites use the private prefix covered by the CI AppArmor profile.
export function installation() {
  const root = realpathSync(mkdtempSync(join(process.env.RVW_TEST_PARENT ?? "/tmp", "rvw-")));
  const prefix = join(root, "Local Apps");
  const env = { PATH: `${root}:${process.env.PATH}`, RVW_PORT: "0", TMPDIR: root };
  for (const name of ["DISPLAY", "XAUTHORITY", "LANG"]) {
    if (process.env[name]) env[name] = process.env[name];
  }
  for (const name of [
    "HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_CONFIG_DIRS",
    "XDG_DATA_DIRS",
    "CODEX_HOME",
    "GEMINI_CLI_HOME",
    "CLAUDE_CONFIG_DIR",
    "ANTIGRAVITY_HOME",
    "ANTIGRAVITY_CONFIG_DIR",
    "GEMINI_HOME",
  ]) {
    env[name] = join(root, name);
    mkdirSync(env[name], { mode: 0o700 });
  }
  if (!mac) env.XDG_DATA_DIRS += ":/usr/local/share:/usr/share";
  for (const opener of ["xdg-open", "open"]) {
    writeFileSync(join(root, opener), '#!/bin/sh\nprintf "%s" "$1" > "$HOME/launch"\n', {
      mode: 0o700,
    });
  }
  const runtime = join(prefix, mac ? "Review Master.app/Contents" : "lib/review-master");
  const executablePath = join(runtime, mac ? "MacOS/Electron" : "review-master");
  const resources = join(runtime, mac ? "Resources" : "resources");
  const rvw = join(resources, "rvw");
  return { root, prefix, env, runtime, executablePath, resources, rvw };
}

// The list shows a check at the click, before it is saved. Wait for the daemon's
// own count before leaving the page or reading the checks anywhere else.
export async function saved(read, count) {
  const until = Date.now() + 10_000;
  for (let n = read(); n !== count; n = read()) {
    assert.ok(Date.now() < until, `The daemon has ${n} of ${count} checks`);
    await setTimeout(50);
  }
}

// The suite runs with nothing moving. "Reset appearance" undoes this.
export const motion = (page, value = "None") => change(page, "viewer.motion", value);

export const change = (page, key, value) => changes(page, [{ key, value }]);

export const changes = (page, values) =>
  page.evaluate(async (changes) => {
    const { owner } = await import("/session.js");
    const reply = await owner("change_settings", { changes });
    // Unread, the request does not count as finished.
    await reply.text();
    if (!reply.ok) throw Error(`A setting was not changed: ${reply.status}`);
  }, values);

// Changes a setting and waits until the page has read the new value. `act` can also be a
// command from outside the page. The settings window's own list says nothing of that.
export async function changeAndRead(page, key, value, act = () => change(page, key, value)) {
  const read = page.waitForResponse(async (r) => {
    if (!r.url().endsWith("/owner/find_settings") || r.request().postData() === "{}") return false;
    // A read that a newer one overtakes has no text.
    const { settings = [] } = await r.json().catch(() => ({}));
    return settings.some((s) => s.key === key && isDeepStrictEqual(s.value, value));
  });
  await Promise.all([read, act()]);
  await page.evaluate(() => new Promise(requestAnimationFrame));
}
