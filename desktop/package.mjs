import { execFileSync } from "node:child_process";
import {
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { join, resolve } from "node:path";

const mac = process.platform === "darwin";
const prefix = resolve(process.argv[2] || "desktop/dist");
const runtime = "desktop/node_modules/electron/dist";
const bundle = join(prefix, mac ? "Review Master.app" : "lib/review-master");
const resources = join(bundle, mac ? "Contents/Resources" : "resources");
const copy = (from, to) => cpSync(from, to, { recursive: true, verbatimSymlinks: true });

if (existsSync(bundle)) {
  const previous = JSON.parse(readFileSync(join(resources, "app/package.json"), "utf8"));
  if (previous.name !== "review-master") throw Error("The destination contains another app");
  rmSync(bundle, { recursive: true });
}
copy(mac ? join(runtime, "Electron.app") : runtime, bundle);
rmSync(join(resources, "default_app.asar"), { force: true });
for (const file of ["package.json", "main.cjs", "preload.cjs", "review-master.png"]) {
  copy(join("desktop", file), join(resources, "app", file));
}
copy("target/release/rvw", join(resources, "rvw"));
for (const file of ["LICENSE", "THIRD-PARTY-NOTICES.txt"]) copy(file, join(resources, file));
if (mac) {
  copy(join(runtime, "LICENSE"), join(resources, "electron-LICENSE"));
  copy(join(runtime, "LICENSES.chromium.html"), join(resources, "LICENSES.chromium.html"));
  // A single ic08 entry carries the original 256px PNG.
  const icon = readFileSync("desktop/review-master.png");
  const header = Buffer.alloc(16);
  header.write("icns");
  header.writeUInt32BE(16 + icon.length, 4);
  header.write("ic08", 8);
  header.writeUInt32BE(8 + icon.length, 12);
  writeFileSync(join(resources, "review-master.icns"), Buffer.concat([header, icon]));
  const plist = join(bundle, "Contents/Info.plist");
  for (const [key, value] of Object.entries({
    CFBundleDisplayName: "Review Master",
    CFBundleIconFile: "review-master.icns",
    CFBundleName: "Review Master",
    CFBundleIdentifier: "org.review-master.desktop",
  })) {
    execFileSync("plutil", ["-replace", key, "-string", value, plist]);
  }
  // Local ad-hoc signature after changing resources on Apple silicon.
  execFileSync("codesign", ["--force", "--sign", "-", bundle]);
} else {
  const executable = join(bundle, "review-master");
  renameSync(join(bundle, "electron"), executable);
  const share = join(prefix, "share");
  copy("desktop/review-master.png", join(share, "icons/hicolor/256x256/apps/review-master.png"));
  mkdirSync(join(share, "applications"), { recursive: true });
  const quoted = executable
    .replaceAll("%", "%%")
    .replace(/["`$\\]/g, "\\$&")
    .replaceAll("\\", "\\\\");
  writeFileSync(
    join(share, "applications/review-master.desktop"),
    `[Desktop Entry]
Type=Application
Name=Review Master
Exec="${quoted}" %u
Icon=review-master
StartupWMClass=review-master
Categories=Development;
Terminal=false
`,
  );
}
