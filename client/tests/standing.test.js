import assert from "node:assert/strict";
import { test } from "node:test";
import { load } from "./load.js";

test("a comment says where it stands with an agent", async () => {
  const { standing, unsaved } = await load("comments/model.ts");
  const said = (by, more) => ({
    by,
    session: by === "agent" ? "a" : undefined,
    body: "Text",
    at: 0,
    draft: false,
    push: false,
    ...more,
  });
  const plain = said("human");
  const push = said("human", { push: true });
  const held = said("human", { draft: true });
  const reply = said("agent");
  for (const [comments, thread, heard, text, kind, rank] of [
    [[plain], {}, true, "Sent", "comment", 1],
    [[held], {}, true, "Held", "held", 1],
    [[push], {}, true, "Push · agent waiting", "heard", 1],
    [[push], {}, false, "Push · for the next agent", "push", 1],
    // Without a connection, or once the review has ended.
    [[push], {}, undefined, "Push", "push", 1],
    [[push], { claimed_by: "a" }, true, "Taken by a", "taken", 1],
    [[push, reply], { claimed_by: "a" }, true, "Answered", "answered", 0],
    // Who waits for pushes does not get what follows one.
    [[push, reply, plain], {}, true, "Sent", "comment", 1],
    [[plain, reply, held], {}, true, "Answered · 1 held", "held", 0],
    [[plain], { state: "declined" }, true, "Declined", "answered", 0],
    [[plain], { state: "resolved" }, true, "Resolved", "resolved", 2],
    [[reply], {}, true, "From an agent", "answered", 0],
  ]) {
    const t = { ...unsaved(null, "", false), ...thread, comments };
    assert.deepEqual(standing(t, heard), { kind, text, rank });
  }
});
