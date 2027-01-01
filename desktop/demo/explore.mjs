// Finding your way in a codebase you don't know. The example is KaTeX, which draws formulas:
// mermaid, which the client uses, brings its source along.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const source = fileURLToPath(new URL("../../client/node_modules/katex", import.meta.url));

// The lines from the first with one text to the next with another.
function lines(path, from, to) {
  const file = join(source, path);
  const all = existsSync(file) ? readFileSync(file, "utf8").split("\n") : [];
  const first = all.findIndex((line) => line.includes(from));
  const last = all.findIndex((line, i) => i >= first && line.includes(to));
  if (first < 0 || last < 0) {
    const missing = first < 0 ? from : to;
    throw Error(`KaTeX has no "${missing}" in ${path}. The reading list in explore.mjs needs it.`);
  }
  return [[first + 1, last + 1]];
}

const readingList = () => ({
  title: "How \\sqrt is drawn",
  items: [
    {
      path: "src/parseTree.ts",
      lines: lines("src/parseTree.ts", "const parser = new", "const parser = new"),
      note: "First the parser turns the text into a tree of nodes.",
    },
    {
      path: "src/functions/sqrt.ts",
      lines: lines("src/functions/sqrt.ts", "htmlBuilder(", "let inner ="),
      note: "The builder for a `sqrt` node. It starts with what is inside.",
    },
    {
      path: "src/delimiter.ts",
      lines: lines("src/delimiter.ts", "const delim = traverseSequence(", "newOptions);"),
      note: "Picks the smallest root sign that is high enough.",
    },
  ],
});

let list;

export default {
  repository: "katex",
  agent: "explain-sqrt",
  opens: "katex",
  prepare({ commit }) {
    list = readingList();
    commit(source, "KaTeX", (path) => !/katex\/(node_modules|dist)$/.test(path));
    return "katex.ts";
  },
  steps(film, { repo, agent }) {
    const { page } = film;
    const find = (selector) => page.locator(selector);
    const line = (text) => find("#source .source").filter({ hasText: text }).first();
    return {
      "Go to file": async () => {
        await film.hold(1500);
        film.say("Go to file", "Ctrl-P");
        await film.press("Control+p");
        await film.until(find(".finder"));
        await film.type("sqrt");
        await film.until(find(".finder button").first());
        await film.hold(1000);
        await film.press("Enter");
        await film.until(line("import {makeSpan, makeVList"));
        await film.hold(1600);
      },
      "Hover documentation": async () => {
        film.say("Hover documentation");
        await film.move(film.name("import {makeSpan, makeVList", "makeVList"), 900);
        await film.until(find(".signature"));
        await film.hold(2800);
      },
      "Go to definition": async () => {
        film.say("Go to definition", "g");
        await film.press("g");
        await film.until(line("export const makeVList"));
        await film.hold(2600);
      },
      "Find references": async () => {
        film.say("Find references", "w");
        await film.press("w");
        const use = find(".navigationResults .results button").filter({ hasText: "colVList" });
        await film.until(use.first());
        await film.hold(2400);
        await film.click(use.first(), 900);
        await film.until(line("const colVList = makeVList("));
        await film.hold(1800);
      },
      Back: async () => {
        film.say("Back", "Alt-Left");
        await film.press("Alt+ArrowLeft");
        await film.until(line("export const makeVList"));
        await film.hold(1200);
        await film.press("Alt+ArrowLeft");
        await film.until(line("import {makeSpan, makeVList"));
        await film.hold(1200);
      },
      "Find in files": async () => {
        film.say("Find in files", "Ctrl-Shift-F");
        await film.press("Control+Shift+f");
        await film.until(page.getByLabel("Search in all files", { exact: true }));
        await film.type("surd");
        const hit = find(".results button").filter({ hasText: "Pick the desired surd" }).first();
        await film.until(hit);
        await film.hold(2300);
        await film.click(hit, 800);
        await film.until(line("Pick the desired surd"));
        await film.hold(2000);
      },
      "Reading list by an agent": async () => {
        film.say("Reading list by an agent");
        agent("reading-list set", { repo, ...list });
        await film.until(find(".note").getByText("First the parser turns"));
        await film.hold(3600);
      },
      "Next entry": async () => {
        film.say("Next entry", "j");
        await film.press("j");
        await film.until(find(".note").getByText("The builder for a"));
        await film.hold(3600);
        await film.press("j");
        await film.until(find(".note").getByText("Picks the smallest"));
        await film.hold(3600);
      },
    };
  },
};
