import { execFileSync } from "node:child_process";
import {
  cpSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readlinkSync,
  realpathSync,
  renameSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { dirname, join, relative, resolve } from "node:path";

const mac = process.platform === "darwin";
const prefix = resolve(process.argv[2] || "desktop/dist");
const runtime = "desktop/node_modules/electron/dist";
const bundle = join(prefix, mac ? "Review Master.app" : "lib/review-master");
const resources = join(bundle, mac ? "Contents/Resources" : "resources");
const copy = (from, to) => cpSync(from, to, { recursive: true, verbatimSymlinks: true });

// Keep the command and the app on the same build. Check for a conflicting
// command before replacing an existing bundle, including a dangling link.
const bin = join(prefix, "bin");
const command = join(bin, "rvw");
// Whoever is only told of Review Master looks for this name.
const alias = join(bin, "review-master");
// Relative links start in the physical directory. Either bin or lib can
// itself be a link. The bundle may not exist yet, so resolve its parent.
const parent = dirname(bundle);
mkdirSync(bin, { recursive: true });
mkdirSync(parent, { recursive: true });
const installed = join(realpathSync(parent), relative(parent, resources), "rvw");
const target = relative(realpathSync(bin), installed);
const previousCommand = lstatSync(command, { throwIfNoEntry: false });
if (previousCommand && (!previousCommand.isSymbolicLink() || readlinkSync(command) !== target)) {
  throw Error(`Another command already exists at ${command}`);
}

const icon = readFileSync("desktop/review-master.png");
if (!icon.subarray(0, 8).equals(Buffer.from("89504e470d0a1a0a", "hex"))) {
  throw Error("Install Git LFS and run git lfs pull before packaging the desktop app.");
}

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
// The shell zooms with the default keys until a page has sent the ones in use.
copy("client/src/shortcuts.json", join(resources, "app/shortcuts.json"));
copy("target/release/rvw", join(resources, "rvw"));
for (const file of ["LICENSE", "THIRD-PARTY-NOTICES.txt"]) copy(file, join(resources, file));
if (mac) {
  copy(join(runtime, "LICENSE"), join(resources, "electron-LICENSE"));
  copy(join(runtime, "LICENSES.chromium.html"), join(resources, "LICENSES.chromium.html"));
  // A single ic08 entry carries the original 256px PNG.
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
if (!previousCommand) symlinkSync(target, command);
// Another program of that name stays, as nothing needs this one.
if (!lstatSync(alias, { throwIfNoEntry: false })) symlinkSync(target, alias);
