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
