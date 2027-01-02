// Writes client/src/icons/<set>.svg, the drawings that client/src/icons/kinds.tsv names, from
// the sets' own repositories:
//   node scripts/file-icons.mjs <folder>
// The folder holds a checkout of each at the commit below. Nothing else needs this: the
// sheets are in the repository.
//
// A name in the table is that of a drawing, "name:color" gives it one color, and
// "name#id:color" takes one path of it.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [, , folder] = process.argv;
if (!folder) throw Error("Name the folder that holds the checkouts.");

// Seti draws for dark windows only. Its white and its darkest grey get a grey of its own
// where they could not be seen.
const seti = {
  white: "light-dark(#4d5a5e,#d4d7d6)",
  ignore: "#6d8086",
  "grey-light": "#6d8086",
  blue: "#519aba",
  green: "#8dc149",
  orange: "#e37933",
  pink: "#f55385",
  purple: "#a074c4",
  red: "#cc3e44",
  yellow: "#cbcb41",
};
// Most of its drawings have a wide margin, and some another size.
const setiBox = {
  dart: "-25 -25 250 250",
  default: "225 125 750 750",
  folder: "-2 -2 36 36",
  go2: "-20 -10 255 255",
  kotlin: "-12 -12 84 84",
  lock: "225 125 750 750",
  vue: "225 125 750 750",
  zig: "-26 -32 205 205",
  zip: "150 50 900 900",
};

const sets = [
  {
    name: "symbols",
    title: "Symbols by Miguel Solorio",
    source: "miguelsolorio/vscode-symbols",
    commit: "a405d32cca082d838ad7739b6d0044dea9dbbb79",
    file: (name) => {
      const path = `src/icons/folders/${name}.svg`;
      return existsSync(join(folder, "vscode-symbols", path))
        ? path
        : `src/icons/files/${name}.svg`;
    },
  },
  {
    name: "material",
    title: "Material Icon Theme by Material Extensions",
    source: "material-extensions/vscode-material-icon-theme",
    commit: "7bcf64979b03f0f4864551b00321c9528dccc221",
    file: (name) => `icons/${name}.svg`,
    light: (name) => `icons/${name}_light.svg`,
  },
  {
    name: "catppuccin",
    title: "Catppuccin Icons by Catppuccin and thang-nm, in Mocha and Latte",
    source: "catppuccin/vscode-icons",
    commit: "b6915da9f6889b683a110aa747de96c2820a537d",
    file: (name) => `icons/mocha/${name}.svg`,
    light: (name) => `icons/latte/${name}.svg`,
  },
  {
    name: "seti",
    title: "Seti UI by Jesse Weed",
    source: "jesseweed/seti-ui",
    commit: "2d6c5e68b4ded73c92dac291845ee44e1182d511",
    file: (name) => `icons/${name}.svg`,
    colors: seti,
    box: (name, box) => setiBox[name] ?? box.replace("0 0 32 32", "4.5 4.5 23 23"),
  },
  {
    name: "outline",
    title: "Tabler Icons by Paweł Kuna",
    source: "tabler/tabler-icons",
    commit: "c85b1d2a4cb0ec82b50c72473d04876f6dcffe42",
    file: (name) => `icons/outline/${name}.svg`,
  },
];

const color = /#[0-9a-f]{3,8}\b/gi;
// The same drawing for light windows has other colors in the same places.
function pair(dark, light) {
  const others = light.match(color) ?? [];
  if (light.replace(color, "") !== dark.replace(color, "")) throw Error("They differ in shape.");
  let at = 0;
  return dark.replace(color, (own) => {
    const other = others[at++];
    return other === own ? own : `light-dark(${other},${own})`;
  });
}

function symbol(set, entry) {
  const [, name, part, tint] = /^([^#:]+)(?:#([^:]+))?(?::(.+))?$/.exec(entry);
  const read = (path) =>
    readFileSync(join(folder, set.source.split("/")[1], path), "utf8").replace(/<!--.*?-->/gs, "");
  let drawing = read(set.file(name));
  const light = set.light?.(name);
  if (light && existsSync(join(folder, set.source.split("/")[1], light)))
    drawing = pair(drawing, read(light));
  const [, attributes, content] = /<svg([^>]*)>(.*)<\/svg>/s.exec(drawing);
  const given = Object.fromEntries(
    [...attributes.matchAll(/([\w:-]+)\s*=\s*["']([^"']*)["']/g)].map(([, key, value]) => [
      key,
      value,
    ]),
  );
  const box =
    given.viewBox ?? `0 0 ${Number.parseInt(given.width, 10)} ${Number.parseInt(given.height, 10)}`;
  let body = content.trim().replace(/\s*\n\s*/g, "\n");
  if (part) body = new RegExp(`<path id="${part}"[^>]*/>`).exec(body)[0];
  const look = Object.entries(given).filter(([key]) => /^(fill|stroke)/.test(key));
  if (tint) {
    const one = set.colors?.[tint] ?? tint;
    body = body
      .replace(/<style.*?<\/style>/gs, "")
      .replace(/\s(class|style)="[^"]*"/g, "")
      // White is a hole there.
      .replace(/\s(fill|stroke)="(?!none)([^"]*)"/g, (_, key, own) =>
        /^(#fff|#ffffff|white)$/i.test(own) ? ` ${key}="var(--panel)"` : ` ${key}="${one}"`,
      );
    look.length = 0;
    look.push(["fill", given.fill === "none" ? "none" : one]);
  }
  // The page's policy refuses inline styles. The same words work as attributes.
  body = body.replace(/\sstyle="([^"]*)"/g, (_, css) =>
    css
      .split(";")
      .filter((rule) => rule.trim())
      .map((rule) => ` ${rule.trim().replace(/\s*:\s*(.*)/, '="$1"')}`)
      .join(""),
  );
  const id = `file-icon-${entry.replace(/[#:]+/g, "-")}`;
  // One document holds all of them, so each gets identifiers of its own.
  const used = new Set(
    [...body.matchAll(/url\(#([^)]+)\)|href="#([^"]+)"/g)].map((m) => m[1] ?? m[2]),
  );
  body = body
    .replace(/\sid="([^"]*)"/g, (_, own) => (used.has(own) ? ` id="${id}-${own}"` : ""))
    .replace(/url\(#([^)]+)\)/g, `url(#${id}-$1)`)
    .replace(/href="#([^"]+)"/g, `href="#${id}-$1"`);
  const all = look.map(([key, value]) => ` ${key}="${value}"`).join("");
  const text = `<symbol id="${id}" viewBox="${set.box?.(name, box) ?? box}"${all}>\n${body}\n</symbol>`;
  // Without a color of its own, a drawing is as quiet as the text beside it.
  return text
    .replaceAll("currentColor", "var(--muted)")
    .replace(/"#([0-9a-f])([0-9a-f])([0-9a-f])"/gi, '"#$1$1$2$2$3$3"')
    .replaceAll('"white"', '"#ffffff"')
    .replaceAll('"black"', '"#000000"');
}

const [head, ...rows] = readFileSync("client/src/icons/kinds.tsv", "utf8")
  .trim()
  .split("\n")
  .map((line) => line.split("\t"));
for (const set of sets) {
  const checkout = join(folder, set.source.split("/")[1]);
  const commit = execFileSync("git", ["-C", checkout, "rev-parse", "HEAD"], { encoding: "utf8" });
  if (commit.trim() !== set.commit) throw Error(`${set.source} is not at ${set.commit}.`);
  const names = new Set(rows.map((row) => row[head.indexOf(set.name)]));
  const symbols = [...names].map((name) => symbol(set, name));
  const sheet = `<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0" aria-hidden="true" class="fileSymbols">
<!-- ${set.title}. MIT license in scripts/licenses/${set.name}.
     https://github.com/${set.source}/tree/${set.commit}
     Written by scripts/file-icons.mjs. -->
${symbols.join("\n")}
</svg>
`;
  if (/<style|style=|<script|NaN|undefined/.test(sheet))
    throw Error(`Unexpected content in ${set.name}.`);
  writeFileSync(`client/src/icons/${set.name}.svg`, sheet);
  console.log(`${set.name}: ${symbols.length} drawings, ${Math.round(sheet.length / 1000)} kB`);
}
