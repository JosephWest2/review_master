// Checks the rows of the parser support pages and prints how many entries have each status.
// An entry is counted once: on its own language's page if it has a row there (`all.*` on
// Every language), otherwise on the first listed page with a row for it.
import { readdirSync, readFileSync } from "node:fs";

const index = readFileSync("docs/parser-support.md", "utf8");
const pages = [...index.matchAll(/^- \[[^\]]+\]\(parser-support\/([a-z-]+)\.md\)$/gm)].map(
  (m) => m[1],
);
const section = index.split("## Statuses")[1].split("\n## ")[0];
const labels = [...section.matchAll(/^\| ([^|]+?) \| [^|]+ \|$/gm)].slice(2).map((m) => m[1]);
const own = { all: "every-language", js: "javascript-typescript", ts: "javascript-typescript" };
Object.assign(own, { py: "python", cs: "csharp" });
const id = /`([a-z]+\.[a-z]+\.[a-z0-9-]+)`/g;
const status = new Map();
const where = new Map();
const errors = [];
for (const file of readdirSync("docs/parser-support")) {
  if (!pages.includes(file.replace(/\.md$/, ""))) errors.push(`${file} is not listed`);
}
for (const page of pages) {
  const text = readFileSync(`docs/parser-support/${page}.md`, "utf8");
  for (const row of text.split("\n").filter((l) => l.startsWith("|") && l.match(id))) {
    const cells = row.slice(1, -1).split(" | ");
    const ids = [...cells.at(-1).matchAll(id)].map((m) => m[1]);
    const states = cells
      .at(-2)
      .split("<br>")
      .map((s) => s.trim());
    const fail = (why) => errors.push(`${page}.md: ${why} in row ${ids.join(", ")}`);
    if (states.length !== 1 && states.length !== ids.length) fail(`${states.length} statuses`);
    for (const s of states) if (!labels.includes(s)) fail(`unknown status '${s}'`);
    ids.forEach((i, n) => {
      const s = states.length === 1 ? states[0] : states[n];
      if (status.has(i) && status.get(i) !== s) fail(`'${s}' disagrees with '${status.get(i)}'`);
      status.set(i, s);
      where.set(i, [...(where.get(i) ?? []), page]);
    });
  }
}
for (const e of errors) console.error(`docs/parser-support/${e}`);
if (errors.length) process.exit(1);
const home = (i) => {
  const page = own[i.split(".")[0]] ?? i.split(".")[0];
  return where.get(i).includes(page) ? page : where.get(i)[0];
};
const count = (test) => [...status.keys()].filter(test).length;
const rows = [["", ...labels, "Total"]];
for (const p of pages)
  rows.push([p, ...labels.map((l) => count((i) => home(i) === p && status.get(i) === l))]);
rows.push(["Total", ...labels.map((l) => count((i) => status.get(i) === l)), status.size]);
for (const r of rows.slice(1, -1)) r.push(r.slice(1).reduce((a, b) => a + b));
const width = rows[0].map((_, c) => Math.max(...rows.map((r) => String(r[c]).length)));
for (const r of rows)
  console.log(r.map((v, c) => String(v)[c ? "padStart" : "padEnd"](width[c])).join("  "));
