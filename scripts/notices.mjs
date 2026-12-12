// Run at the repository root after npm ci. Include all resolved Rust crates for
// the host (including build tools) and the client's production dependencies.
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";

const read = (path) => readFileSync(path, "utf8").trim();
const run = (command, ...args) =>
  execFileSync(command, args, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });

function notice(dir, name, version, license) {
  const files = readdirSync(dir, { withFileTypes: true })
    .filter((f) => f.isFile() && /^(licen[cs]e|notice|copying)(?:\b|_)/i.test(f.name))
    .map((f) => join(dir, f.name))
    .sort();

  // Both crates omit the workspace LICENSE from their published archives.
  // Upstream Michael-F-Bryan/include_dir at d742c6fffce99ee89da91b934e7ce6fb2a82680c.
  if (!files.length && ["include_dir", "include_dir_macros"].includes(name)) {
    files.push("scripts/licenses/include_dir");
  }
  // defmt's compatibility shim and its dependency are published from the
  // same workspace commit (719491ca3529abd07205165b9b10e4d988552bc2).
  // Only the latter archive includes the two license files.
  if (!files.length && name === "defmt" && version === "0.3.101") {
    const upstream = metadata.packages.find((p) => p.name === name && p.version === "1.2.0");
    if (upstream) {
      for (const file of ["LICENSE-APACHE", "LICENSE-MIT"]) {
        files.push(join(dirname(upstream.manifest_path), file));
      }
    }
  }
  // Some grammar archives omit LICENSE. Copies come from the repositories
  // and commits in Cargo.toml and .cargo_vcs_info.json of those exact crates.
  if (!files.length && name.startsWith("tree-sitter-")) {
    files.push(`scripts/licenses/${name}-${version}`);
  }
  if (!files.length) throw new Error(`Missing license text for ${name} ${version}`);

  console.log(`\n=== ${name} ${version} (${license}) ===\n`);
  for (const file of files) console.log(read(file));
}

const host = run("rustc", "-vV").match(/^host: (.+)$/m)[1];
const metadata = JSON.parse(
  run("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", host),
);
for (const pkg of metadata.packages) {
  if (pkg.source) notice(dirname(pkg.manifest_path), pkg.name, pkg.version, pkg.license);
}

const { packages } = JSON.parse(read("client/package-lock.json"));
for (const [path, pkg] of Object.entries(packages)) {
  if (path && !pkg.dev) {
    notice(join("client", path), path.split("node_modules/").at(-1), pkg.version, pkg.license);
  }
}

const { devDependencies } = JSON.parse(read("desktop/package.json"));
console.log(`\n=== Electron ${devDependencies.electron} (MIT, desktop only) ===\n`);
console.log(read("scripts/licenses/electron"));
console.log("\nThe desktop bundle also carries Chromium and Node.js notices in LICENSES.chromium.html.");
