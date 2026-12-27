import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { parts } from "./parts.mjs";

test("every phase of the desktop tests is in one part, and the checks run every part", () => {
  const listed = Object.values(parts).flat();
  const twice = listed.filter((name, i) => listed.indexOf(name) !== i);
  assert.deepEqual(twice, [], "phases in two parts");

  const files = readdirSync("desktop").filter((name) => /(?<!\.test)\.mjs$/.test(name));
  const source = files.map((name) => readFileSync(`desktop/${name}`, "utf8")).join("\n");
  // A name can hold a value, such as `${client} destinations`.
  const named = [...source.matchAll(/\bphase\(\s*(["`])(.+?)\1/g)].map(([, , name]) => name);
  assert.ok(named.length > 90);
  const missing = named.filter((name) => {
    const form = new RegExp(`^${name.replace(/\$\{.+?\}/g, ".+")}$`);
    return !listed.some((phase) => form.test(phase));
  });
  assert.deepEqual(missing, ["installation"], "phases in no part");

  const checks = readFileSync(".github/workflows/checks.yml", "utf8");
  const run = [...checks.match(/^ +part: \[(.+)\]$/m)[1].matchAll(/desktop (\w+)/g)];
  assert.deepEqual(
    run.map(([, part]) => part),
    Object.keys(parts),
  );
});
