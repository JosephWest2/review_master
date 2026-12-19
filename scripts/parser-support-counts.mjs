// Checks that the count tables in docs/parser-support.md match the rows of its pages.
import { readFileSync } from "node:fs";

const index = readFileSync("docs/parser-support.md", "utf8");
const pages = [
  ...index.matchAll(/^\| \[[^\]]+\]\(parser-support\/([a-z-]+)\.md\)((?: \| \d+)+) \|$/gm),
];
const totals = [...index.matchAll(/^\| ([A-Z][^|]*?) \| [^|]+ \| (\d+) \|$/gm)];
const labels = totals.map((m) => m[1]);
const own = { all: "every-language", js: "javascript-typescript", ts: "javascript-typescript" };
Object.assign(own, { py: "python", cs: "csharp" });
const id = /`([a-z]+\.[a-z]+\.[a-z0-9-]+)`/g;
const status = new Map();
const where = new Map();
for (const [, page] of pages) {
  const text = readFileSync(`docs/parser-support/${page}.md`, "utf8");
  for (const row of text.split("\n").filter((l) => l.startsWith("|") && l.match(id))) {
    const cells = row.slice(1, -1).split(" | ");
    const ids = [...cells.at(-1).matchAll(id)].map((m) => m[1]);
    const states = cells
      .at(-2)
      .split("<br>")
      .map((s) => s.trim());
    ids.forEach((i, n) => {
      status.set(i, states.length === 1 ? states[0] : states[n]);
      where.set(i, [...(where.get(i) ?? []), page]);
    });
  }
}
const home = (i) => {
  const prefix = i.split(".")[0];
  const page = own[prefix] ?? prefix;
  return where.get(i).includes(page) ? page : where.get(i)[0];
};
const count = (test) => [...status.keys()].filter(test).length;
const want = pages.map(
  ([, p]) =>
    `${p}${labels.map((l) => ` ${count((i) => home(i) === p && status.get(i) === l)}`).join("")}`,
);
const have = pages.map(([, p, cells]) => `${p}${cells.replaceAll(" |", "")}`);
want.push(
  ...labels.map((l) => `${l} ${count((i) => status.get(i) === l)}`),
  `total ${status.size}`,
);
have.push(
  ...totals.map((m) => `${m[1]} ${m[2]}`),
  `total ${index.match(/\*\*Total\*\* \| \| \*\*(\d+)/)[1]}`,
);
const wrong = want.filter((w, n) => w !== have[n]);
for (const w of wrong)
  console.error(`docs/parser-support.md: counts '${have[want.indexOf(w)]}' should be '${w}'`);
process.exit(wrong.length ? 1 : 0);
