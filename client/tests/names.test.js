import assert from "node:assert/strict";
import { test } from "node:test";
import { load } from "./load.js";

test("names are in the order of the daemon", async () => {
  const { inOrder } = await load("api.ts");
  const names = ["a", "a-b", "a/", "ab", "é", "Ａ", "😀", "😀a", "😁"];
  const files = new Map(names.map((name) => [name]).reverse());
  assert.deepEqual([...inOrder(files).keys()], names);
});

test("agents without a name are short and told apart", async () => {
  const { by } = await load("api.ts");
  const [one, two] = ["0", "1"].map((c) => `session-${c.repeat(32)}`);
  const alone = (name) => by({ agent: name, session: name });
  assert.equal(alone(one), "session-00000000");
  assert.notEqual(alone(one), alone(two));
  assert.equal(
    by({ agent: "Codex", session: two }),
    "Codex · session-11111111",
  );
  assert.equal(
    by({ agent: "Codex", session: "session-login" }),
    "Codex · session-login",
  );
});

test("a custom property is one name where styles are written", async () => {
  const { wordAt } = await load("viewer/selection.ts");
  const text = "a { --my-colour: var(--ink); top: x--y }";
  const at = (part, language) =>
    wordAt(text, text.indexOf(part), false, language)?.word;
  assert.equal(at("colour", "css"), "--my-colour");
  assert.equal(at("--ink", "scss"), "--ink");
  assert.equal(at("y }", "css"), "y");
  assert.equal(at("colour", "typescript"), "colour");
  // Beside a script, `--count` can also be a name that is counted down.
  for (const [text, name] of [
    ["a { --gap: 1rem; }", "--gap"],
    ["top: var( --gap);", "--gap"],
    ['el.style.setProperty("--gap", 0)', "--gap"],
    ["<p style:--gap={wide}>", "--gap"],
    ["if (--gap) stop();", "gap"],
    ["--gap;", "gap"],
  ])
    assert.equal(wordAt(text, text.indexOf("gap"), false, "vue").word, name);
  assert.equal(wordAt("echo $name", 6, false, "shell").word, "name");
  assert.equal(wordAt("echo $name", 6, false, "php").word, "$name");
});
