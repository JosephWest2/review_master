import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import {
  accessSync,
  constants,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const read = (path) => readFileSync(path, "utf8");

test("a linked bin directory still runs the installed app's command", (t) => {
  const home = mkdtempSync(join(tmpdir(), "Linked bin-"));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const prefix = join(home, ".local");
  mkdirSync(prefix);
  mkdirSync(join(home, "bin"));
  symlinkSync("../bin", join(prefix, "bin"));
  const mac = process.platform === "darwin";
  if (!mac) {
    mkdirSync(join(home, "apps"));
    symlinkSync("../apps", join(prefix, "lib"));
  }
  const resources = mac ? "Review Master.app/Contents/Resources" : "lib/review-master/resources";
  const command = join(prefix, "bin/rvw");
  const install = () => execFileSync(process.execPath, ["desktop/package.mjs", prefix]);
  install();
  assert.equal(realpathSync(command), realpathSync(join(prefix, resources, "rvw")));
  // Another program with the longer name does not get in the way.
  const named = join(prefix, "bin/review-master");
  assert.equal(realpathSync(named), realpathSync(command));
  rmSync(named);
  writeFileSync(named, "unrelated");
  install();
  assert.equal(read(named), "unrelated");
  assert.equal(realpathSync(command), realpathSync(join(prefix, resources, "rvw")));
});

test("the installed command uses the app's binary and notices", (t) => {
  const prefix = mkdtempSync(join(tmpdir(), "Local Apps-"));
  t.after(() => rmSync(prefix, { recursive: true, force: true }));
  const install = () =>
    execFileSync(process.execPath, ["desktop/package.mjs", prefix], { stdio: "pipe" });
  install();
  const mac = process.platform === "darwin";
  const bundle = join(prefix, mac ? "Review Master.app/Contents/Resources" : "lib/review-master");
  const resources = mac ? bundle : join(bundle, "resources");
  const command = join(prefix, "bin/rvw");
  accessSync(command, constants.X_OK);
  assert.equal(realpathSync(command), realpathSync(join(resources, "rvw")));

  const notices = read(join(resources, "THIRD-PARTY-NOTICES.txt"));
  assert.ok(notices === read("THIRD-PARTY-NOTICES.txt"));
  const required = [
    "=== CPython 3.14.10",
    read("scripts/licenses/cpython").trim(),
    "Copyright notices for The Rust Standard Library",
    "compiler-builtins is derived from LLVM's compiler-rt",
    "sqlite3/sqlite3.h",
    "May you do good and not evil",
    "COPYRIGHT AND PERMISSION NOTICE (ICU 58 and later)",
    "queries/highlights-jsx.scm",
    "tree-sitter-markdown/queries/highlights.scm",
    "onig_sys 69.9.3 / oniguruma/COPYING",
    read("scripts/licenses/definitions").trim(),
    "=== Inter 4.1 ",
    read("scripts/licenses/inter").trim(),
    "=== rolldown ",
    "=== vite ",
    "=== mermaid ",
    read("client/node_modules/mermaid/LICENSE").trim(),
    read("client/node_modules/mermaid/THIRD_PARTY_NOTICES").trim(),
  ];
  if (!mac) {
    required.push(
      "vendor/dbus/COPYING",
      "The Academic Free License\nv. 2.1",
      "Version 2, June 1991",
      "The following copyright applies to code from the Tcl distribution.",
    );
  }
  for (const text of required) assert.ok(notices.includes(text), `Missing notice: ${text}`);
  assert.ok(/tree-sitter-typescript\/tree\/[a-f0-9]{40}\nqueries\/highlights\.scm/.test(notices));
  assert.ok(notices.includes(read("client/node_modules/solid-js/LICENSE").trim()));
  for (const font of [
    "commit-mono",
    "jetbrains-mono",
    "fira-code",
    "source-code-pro",
    "ibm-plex-mono",
  ]) {
    const name = `@fontsource/${font}`;
    assert.ok(notices.includes(`=== ${name} `), `Missing font notice for ${name}`);
    assert.ok(notices.includes(read(`client/node_modules/${name}/LICENSE`).trim()));
  }
  const [, adobe] = notices.split("=== @fontsource/source-code-pro ");
  assert.ok(
    adobe
      .split("\n=== ")[0]
      .includes("© 2023 Adobe (http://www.adobe.com/), with Reserved Font Name ‘Source’"),
  );

  const runtime = "desktop/node_modules/electron/dist";
  const license = read(join(bundle, mac ? "electron-LICENSE" : "LICENSE"));
  assert.equal(license, read(join(runtime, "LICENSE")));
  assert.ok(notices.includes(license.trim()));
  const chromium = "LICENSES.chromium.html";
  assert.ok(notices.includes(mac ? chromium : `../${chromium}`));
  const credits = read(join(bundle, chromium));
  assert.ok(credits === read(join(runtime, chromium)));
  assert.ok(credits.includes("Node.js contributors"));
  assert.ok(credits.includes("The Chromium Authors"));

  // A checkout without Git LFS should leave an existing installation usable.
  const checkout = join(prefix, "checkout");
  mkdirSync(join(checkout, "desktop"), { recursive: true });
  writeFileSync(
    join(checkout, "desktop/review-master.png"),
    "version https://git-lfs.github.com/spec/v1\n",
  );
  assert.throws(
    () =>
      execFileSync(process.execPath, [join(process.cwd(), "desktop/package.mjs"), prefix], {
        cwd: checkout,
        stdio: "pipe",
      }),
    /git lfs pull/,
  );
  accessSync(command, constants.X_OK);
  assert.ok(read(join(resources, "THIRD-PARTY-NOTICES.txt")) === notices);

  rmSync(command);
  writeFileSync(command, "unrelated");
  assert.throws(install, /Another command already exists/);
  assert.equal(read(command), "unrelated");
});
