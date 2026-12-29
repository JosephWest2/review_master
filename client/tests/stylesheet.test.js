import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

const folder = new URL("../src/", import.meta.url);
const read = (name) => readFileSync(new URL(name, folder), "utf8");
const all = (text, pattern) =>
  [...new Set([...text.matchAll(pattern)].map((match) => match[1]))].sort();

// People's own stylesheets use these names, so a release cannot drop one.
test("every name the guide promises to a person's stylesheet is in use", () => {
  const guide = read("../../docs/using.md")
    .split("### Your own CSS")[1]
    .split("\n## ")[0];
  const files = readdirSync(folder, { recursive: true });
  const styles = files.filter((name) => name.endsWith(".css")).map(read);
  const scripts = files.filter((name) => /\.tsx?$/.test(name)).map(read);

  const used = all(styles.join("\n"), /var\((--[\w-]+)/g);
  const names = all(guide, /`(--[\w-]+)`/g);
  assert.ok(names.length > 25);
  assert.deepEqual(
    names.filter((name) => !used.includes(name)),
    [],
  );
  const areas = [
    ...scripts
      .join("\n")
      .matchAll(
        /(?:\barea=|data-area=(?:\{props\.document \? )?|\.area = |area \?\? )"([\w-]+)"/g,
      ),
  ].map((match) => match[1]);
  // Several places share a name, so one that loses it shows in the count.
  assert.equal(areas.length, 23);
  assert.deepEqual(
    [...new Set(areas)].sort(),
    all(guide, /`\[data-area="([\w-]+)"\]`/g),
  );
});
