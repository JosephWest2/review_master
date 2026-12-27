import assert from "node:assert/strict";
import { test } from "node:test";
import { load } from "./load.js";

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
