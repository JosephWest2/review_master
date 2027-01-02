import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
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
// The color schemes as themes.css has them, and whether each is a light one.
export const schemes = [
  ["One Dark", false],
  ...readFileSync(new URL("../client/src/themes.css", import.meta.url), "utf8")
    .matchAll(/data-theme="(.+)"\] \{\n {2}color-scheme: (\w+)/g)
    .map(([, name, kind]) => [name, kind === "light"]),
];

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

// What the root of the page has for the settings of its look: a custom property, or data.
const percent = (value) => String(value / 100);
const systemFonts = new Map([
  ["System", "system-ui"],
  ["System monospace", "ui-monospace"],
]);
const font = (name) => systemFonts.get(name) ?? JSON.stringify(name);
const looks = {
  "viewer.interface_scale": percent,
  "viewer.code_scale": percent,
  "viewer.prose_scale": percent,
  "viewer.line_spacing": percent,
  "viewer.list_spacing": percent,
  "viewer.note_height": (value) => `${value}vh`,
  "viewer.document_width": (value) => (value ? `${Math.max(40, value)}ch` : "100cqw"),
  "viewer.card_lines": String,
  "viewer.tab_width": String,
  "viewer.interface_font": font,
  "viewer.code_font": font,
  "viewer.color_scheme": String,
};
const onRoot = (key) => key in looks || key.startsWith("viewer.show.");

// Changes settings and waits until the page goes by them. Those of its look can be there
// before, and without a value get their default. Any other needs a new value. `act` can be
// a command from outside the page.
export async function changeAndRead(page, values, act) {
  const all = Object.entries(values);
  const late = (keys) => (cause) => {
    throw Error(`The page does not go by ${keys.join(", ")}: ${cause.message}`, { cause });
  };
  // Nothing shows that the page has one of the others, so wait until it reads the new
  // value. The settings window's own list says nothing of that.
  const others = all.filter(([key]) => !onRoot(key));
  const read =
    others.length &&
    page
      .waitForResponse(async (r) => {
        if (!r.url().endsWith("/owner/find_settings") || r.request().postData() === "{}")
          return false;
        // A read that a newer one overtakes has no text.
        const { settings = [] } = await r.json().catch(() => ({}));
        return others.every(([key, value]) =>
          settings.some((s) => s.key === key && isDeepStrictEqual(s.value, value)),
        );
      })
      .catch(late(others.map(([key]) => key)));
  const changed = act
    ? act()
    : changes(
        page,
        all.map(([key, value]) => ({ key, value })),
      );
  await Promise.all([read, changed]);
  const shown = all.filter(([key]) => onRoot(key));
  const reset = shown.filter(([, value]) => value === undefined).map(([key]) => key);
  const defaults = reset.length ? await page.evaluate(readSettings, reset) : {};
  const expected = shown.map(([key, value = defaults[key]]) => [
    key.replace("viewer.", ""),
    looks[key]?.(value) ?? value,
  ]);
  await page.waitForFunction(isShown, expected).catch(late(shown.map(([key]) => key)));
  await page.evaluate(() => new Promise(requestAnimationFrame));
}

// These run in the page.
async function readSettings(keys) {
  const { owner } = await import("/session.js");
  const { settings } = await (await owner("find_settings", { keys })).json();
  return Object.fromEntries(settings.map(({ key, value }) => [key, value]));
}
function isShown(expected) {
  const root = document.documentElement;
  const style = getComputedStyle(root);
  return expected.every(([name, value]) => {
    if (name === "color_scheme") return root.dataset.theme === value;
    if (name.startsWith("show."))
      return (root.dataset.hide ?? "").split(" ").includes(name.slice(5)) !== value;
    return style.getPropertyValue(`--${name.replaceAll("_", "-")}`) === value;
  });
}
