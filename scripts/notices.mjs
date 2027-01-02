// Run at the repository root after make client. The desktop download is optional.
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";

const read = (path) => readFileSync(path, "utf8").trim();
const run = (command, ...args) =>
  execFileSync(command, args, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });

function notice(dir, name, version, license, source) {
  const files = readdirSync(dir, { withFileTypes: true })
    .filter(
      (f) =>
        f.isFile() &&
        /^(?:(?:un|third-party-)?licen[cs]e|(?:third_party_)?notices?|copying|copyright)(?:\b|_)/i.test(
          f.name,
        ),
    )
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
  // and commits in Cargo.toml and .cargo_vcs_info.json of those exact crates,
  // except tree-sitter-less, whose repository added it later, in 929704772c.
  if (!files.length && name.startsWith("tree-sitter-")) {
    files.push(`scripts/licenses/${name}-${version}`);
  }
  if (!files.length) throw new Error(`Missing license text for ${name} ${version}`);

  console.log(`\n=== ${name} ${version} (${license}) ===\n`);
  console.log(source);
  for (const file of files) console.log(read(file));
}

// Upstream texts inside published crates, in addition to the wrapper licenses.
const nested = {
  "libdbus-sys": ["vendor/dbus/COPYING"],
  onig_sys: ["oniguruma/COPYING"],
  "openssl-src": ["openssl/LICENSE.txt"],
  "regex-syntax": ["src/unicode_tables/LICENSE-UNICODE"],
  "tracing-core": ["src/spin/LICENSE"],
  "tree-sitter": ["src/unicode/LICENSE"],
};

// COPYING points to the individual source files for copyright holders.
// Keep additional notices (notably Tcl in dbus-hash.c) intact.
function dbusNotices(dir) {
  const dbus = read(join(dir, "vendor/dbus/NEWS")).match(/^dbus (\S+)/)[1];
  console.log(`\n=== D-Bus (libdbus) ${dbus} (AFL-2.1 OR GPL-2.0-or-later) ===`);
  const sources = read(join(dir, "build_vendored.rs")).match(/vendor\/dbus\/dbus\/[\w-]+\.c/g);
  const copyrights = new Set();
  for (const file of [...sources, "vendor/dbus/dbus/dbus-test-tap.h"]) {
    for (const [comment] of read(join(dir, file)).matchAll(/\/\*[\s\S]*?\*\//g)) {
      if (!comment.includes("Copyright")) continue;
      if (comment.includes("Licensed under the Academic Free License")) {
        for (const line of comment.match(/Copyright .+/g)) copyrights.add(line);
      } else {
        console.log(`\n--- ${file} ---\n${comment}`);
      }
    }
  }
  console.log([...copyrights].sort().join("\n"));
}

function crate(pkg) {
  const { name, version, license, repository } = pkg;
  const dir = dirname(pkg.manifest_path);
  // A git dependency is pinned by the commit after `#` in its source.
  const commit = pkg.source.startsWith("git+") && pkg.source.split("#")[1];
  let source = commit
    ? `${repository}/tree/${commit}`
    : `https://crates.io/crates/${name}/${version}`;
  if (name.startsWith("tree-sitter-") && name !== "tree-sitter-language") {
    const packed = commit || JSON.parse(read(join(dir, ".cargo_vcs_info.json"))).git.sha1;
    // That commit of fluent-tooling was never published. This one has the same files.
    const sha1 =
      packed === "b55e44de2dfc65a4e5149fa1aa827b98d1f85f1c"
        ? "39b017d2ec7f72a91a9850c7d943990c4339120b"
        : packed;
    const own = ["tree-sitter-hcl", "tree-sitter-graphql"].includes(name);
    const queries = own
      ? []
      : [
          {
            "tree-sitter-md": "tree-sitter-markdown/queries/highlights.scm",
            "tree-sitter-xml": "queries/xml/highlights.scm",
          }[name] ?? "queries/highlights.scm",
        ];
    if (name === "tree-sitter-javascript") queries.push("queries/highlights-jsx.scm");
    source += own
      ? `\nGrammar: ${repository}/tree/${sha1}\nReview Master writes its own highlight query for it.`
      : `\nGrammar and highlight queries: ${repository}/tree/${sha1}\n${queries.join("\n")}`;
    if (["tree-sitter-fluent", "tree-sitter-make", "tree-sitter-proto"].includes(name)) {
      source += "\nReview Master renames some captures in this query.";
    }
    if (name === "tree-sitter-less") {
      source += "\nReview Master combines this query with the CSS query.";
    }
    if (name === "tree-sitter-go") {
      source +=
        "\nReview Master adds type captures for the operand of new and make and a lone type argument.";
    }
    if (name === "tree-sitter-typescript") {
      source +=
        "\nReview Master adjusts the parameter capture and combines this query with JavaScript.";
    }
  }
  notice(dir, name, version, license, source);

  if (name === "libsqlite3-sys") {
    const header = read(join(dir, "sqlite3/sqlite3.h"));
    const sqlite = header.match(/^#define SQLITE_VERSION\s+"([^"]+)"/m)[1];
    const blessing = header.match(/^\/\*\n([\s\S]*?)\n\*{5,}/)[1];
    console.log(`\n=== SQLite ${sqlite} (${name} ${version}, sqlite3/sqlite3.h) ===\n`);
    console.log(blessing.replace(/^\*\* ?/gm, ""));
  }
  if (name === "libdbus-sys") dbusNotices(dir);
  for (const file of nested[name] ?? []) {
    console.log(`\n--- ${name} ${version} / ${file} ---\n`);
    console.log(read(join(dir, file)));
  }
}

const rustc = run("rustc", "-vV");
const host = rustc.match(/^host: (.+)$/m)[1];
const release = rustc.match(/^release: (.+)$/m)[1];
const rust = join(run("rustc", "--print", "sysroot").trim(), "share/doc/rust");
console.log(`=== Rust Standard Library and compiler builtins ${release} (${host}) ===\n`);
console.log(read(`scripts/licenses/rust-${release}`));
// rustc ships this report even without the optional rust-docs component.
// Strip markup before decoding the report's decimal character references.
console.log("\n--- Rust distribution / COPYRIGHT-library.html ---\n");
console.log(
  read(join(rust, "COPYRIGHT-library.html"))
    .replace(/<[^>]+>/g, "")
    .replace(/&#(\d+);/g, (_, n) => String.fromCodePoint(Number(n)))
    .replace(/\n(?:[ \t]*\n)+/g, "\n\n"),
);
const terms = ["Apache-2.0", "BSD-2-Clause", "Unicode-3.0"];
if (process.platform === "linux") {
  // Include GCC runtime terms for builds using GCC startup objects.
  terms.push("GPL-3.0-or-later", "GCC-exception-3.1");
}
for (const term of terms) {
  console.log(`\n--- Rust distribution / licenses/${term}.txt ---\n`);
  console.log(read(join(rust, "licenses", `${term}.txt`)));
}

console.log("\nRust crates resolved for the host, including build tools and optional sources");
const metadata = JSON.parse(
  run("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", host),
);
for (const pkg of metadata.packages) {
  if (pkg.source) crate(pkg);
}

// The packages of the syntax definitions in the binary, as audited at the commits
// that the two-face crate packs. One without a license here must not be added.
const definitions = read("scripts/licenses/definitions");
for (const line of read("crates/intelligence/definitions.tsv").split("\n")) {
  const name = line.split("\t")[1];
  if (!definitions.includes(`--- ${name} (`)) throw new Error(`Missing license of ${name}`);
}
console.log("\n=== Syntax definitions for languages without a grammar ===\n");
console.log(definitions);

// Each sheet of drawings says where it is from.
for (const name of ["symbols", "material", "catppuccin", "seti", "outline"]) {
  const [, title, source] = /<!-- (.+?)\. MIT license.*?(https:\S+)/s.exec(
    read(`client/src/icons/${name}.svg`),
  );
  console.log(`\n=== ${title} (MIT, file and folder icons) ===\n\n${source}`);
  console.log(read(`scripts/licenses/${name}`));
}

console.log("\n=== Inter 4.1 (OFL-1.1, interface font) ===\n");
console.log("https://github.com/rsms/inter/releases/tag/v4.1");
console.log("Reduced to the weights and features that Review Master uses.\n");
console.log(read("scripts/licenses/inter"));

console.log("\nProduction client packages and the Vite/Rolldown modulepreload polyfill");
const { packages } = JSON.parse(read("client/package-lock.json"));
// These fonts carry a copyright in their name table that their LICENSE lacks.
const fonts = {
  "node_modules/@fontsource/commit-mono":
    "Copyright 2023 Commit Mono authors (https://github.com/eigilnikolajsen/commit-mono)",
  "node_modules/@fontsource/source-code-pro":
    "© 2023 Adobe (http://www.adobe.com/), with Reserved Font Name ‘Source’",
};
for (const [path, pkg] of Object.entries(packages)) {
  if (path && (!pkg.dev || path === "node_modules/vite" || path === "node_modules/rolldown")) {
    notice(
      join("client", path),
      path.split("node_modules/").at(-1),
      pkg.version,
      pkg.license,
      pkg.resolved,
    );
    if (fonts[path]) console.log(`\n${fonts[path]}`);
  }
}

const { devDependencies } = JSON.parse(read("desktop/package.json"));
console.log(`\n=== Electron ${devDependencies.electron} (MIT, desktop only) ===\n`);
console.log(`https://github.com/electron/electron/releases/tag/v${devDependencies.electron}`);
console.log(read("scripts/licenses/electron"));
const chromium =
  process.platform === "darwin" ? "LICENSES.chromium.html" : "../LICENSES.chromium.html";
console.log(
  `\nChromium and Node.js notices in the desktop bundle, relative to this file: ${chromium}`,
);

console.log(`
=== CPython 3.14.10 (Python Software Foundation License Version 2) ===
Copyright (c) 2001 Python Software Foundation; All Rights Reserved
https://github.com/python/cpython/tree/v3.14.10
Python/bltinmodule.c and Lib/statistics.py are reproduced as read-only
reference text, split into lines and annotated for syntax highlighting.
The bundled summaries are original to Review Master.
`);
console.log(read("scripts/licenses/cpython"));
