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
  const sent = { id: "th_1" };
  const nameless = `session-${"0a".repeat(16)}`;
  const got = { ...sent, received_by: "a" };
  for (const [comments, thread, heard, text, kind, rank] of [
    [[plain], {}, true, "Sent", "comment", 1],
    [[held], {}, true, "Held", "held", 1],
    // While it is written, an agent that waits gets it at once.
    [[push], {}, true, "Push · an agent has been waiting", "push", 1],
    [[push], {}, false, "Push · for the next agent", "push", 1],
    [[push], {}, undefined, "Push", "push", 1],
    // An agent that waits did not get one that is there already.
    [[push], sent, true, "Push · for the next agent", "push", 1],
    [[push], sent, undefined, "Push", "push", 1],
    // One that got it has it, whether or not it waits for more.
    [[push], got, true, "Push · received by a", "received", 1],
    [[push], got, false, "Push · received by a", "received", 1],
    [[push], { ...got, claimed_by: "b" }, true, "Taken by b", "taken", 1],
    [
      [push],
      { ...sent, received_by: nameless },
      true,
      "Push · received by an agent",
      "received",
      1,
    ],
    [
      [push],
      { ...sent, claimed_by: nameless },
      true,
      "Taken by an agent",
      "taken",
      1,
    ],
    [[push, reply], got, true, "Answered", "answered", 0],
    [[push, reply, plain], got, true, "Sent", "comment", 1],
    [[push, reply], { claimed_by: "a" }, true, "Answered", "answered", 0],
    // Who waits for pushes does not get what follows one.
    [[push, reply, plain], {}, true, "Sent", "comment", 1],
    [[plain, reply, held], {}, true, "Answered · 1 held", "held", 0],
    [[plain], { state: "declined" }, true, "Declined", "answered", 0],
    [[plain], { state: "resolved" }, true, "Resolved", "resolved", 2],
    [[reply], {}, true, "From an agent", "answered", 0],
  ]) {
    const t = { ...unsaved(null, "", false), ...thread, comments };
    assert.deepEqual(standing(t, { heard }), { kind, text, rank });
  }
  // Nobody works on a review that has ended.
  for (const [comments, thread, text, kind] of [
    [[push], sent, "Push", "push"],
    [[push], got, "Push", "push"],
    [[push], { ...sent, claimed_by: "a" }, "Push", "push"],
    [[plain], { ...sent, claimed_by: "a" }, "Sent", "comment"],
  ]) {
    const t = { ...unsaved(null, "", false), ...thread, comments };
    const stands = standing(t, { heard: true, ended: true });
    assert.deepEqual(stands, { kind, text, rank: 1 });
  }
});

test("the comment that needs the person gives a mark its sign", async () => {
  const { byTurn } = await load("viewer/markers.ts");
  const marks = [{ rank: 2 }, { rank: 1 }, {}, { rank: 0 }];
  const order = marks.sort(byTurn).map((mark) => mark.rank);
  assert.deepEqual(order, [undefined, 0, 1, 2]);
  // Of those that wait for an agent, a push that nobody has yet needs them most.
  const waiting = ["comment", "taken", "received", "push", "held"];
  const kinds = waiting.map((kind) => ({ kind, rank: 1 })).sort(byTurn);
  assert.deepEqual(
    kinds.map((mark) => mark.kind),
    waiting.reverse(),
  );
});
