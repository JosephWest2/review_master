import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";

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
