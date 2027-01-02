import {
  type Comparison,
  called,
  type Interval,
  request,
  type Side,
  type Target,
} from "../api";
import { selectedRange, selectionBounds, type Viewer } from "../viewer/target";

export type Anchor = {
  path: string;
  exploration_id?: string;
  // Head, if an agent leaves it out.
  side?: Side;
  lines?: Interval;
  columns?: Interval;
} | null;
// Whether a comment is about an entry of the reading list.
export function within(
  { path, side, lines }: NonNullable<Anchor>,
  entry: Target,
) {
  if (path !== entry.path) return false;
  if (!lines || !(entry.lines?.length || entry.base_lines?.length)) return true;
  const ranges = side === "base" ? entry.base_lines : entry.lines;
  return !!ranges?.some(([a, b]) => lines[0] <= b && lines[1] >= a);
}
export interface Comment {
  by: "agent" | "human";
  session?: string;
  body: string;
  at: number;
  draft: boolean;
  push: boolean;
}
interface Location {
  data: Anchor;
  summary: string;
  quote?: string;
  source?: NonNullable<Anchor> & { commit: string | null };
}
export interface Thread {
  id: string;
  revision: number | null;
  state: "open" | "resolved" | "addressed" | "declined";
  state_session?: string;
  // The person's reply or change of the state is the latest.
  person_last?: boolean;
  claimed_by: string | null;
  // The agent whose wait returned a push that nobody has claimed.
  received_by?: string;
  addressed_in: number | null;
  outdated: boolean;
  original: Location;
  anchor: Location;
  comments: Comment[];
  intent?: string; // Legacy display only.
}

// What a person has written and not sent, or as it will be: held or not.
export function unsaved(
  data: Anchor,
  body: string,
  push: boolean,
  draft = true,
): Thread {
  const location = { data, summary: "" };
  return {
    id: "",
    revision: null,
    state: "open",
    claimed_by: null,
    addressed_in: null,
    outdated: false,
    original: location,
    anchor: location,
    comments: [{ by: "human", at: 0, body, draft, push }],
  };
}

export function answer(t: Thread) {
  return t.comments.findIndex((c, i) => i > 0 && c.by === "agent" && !c.draft);
}

/** The name of an agent within a sentence. */
export const agentName = (session: string) =>
  called(session).replace(/^An agent$/, "an agent");

// Each has a sign of its own in feedback.css: "push" is one that no agent has yet, and
// "received" one that an agent has and has not claimed.
export type Kind =
  | "draft"
  | "held"
  | "comment"
  | "push"
  | "received"
  | "taken"
  | "answered"
  | "resolved";

// Where a comment stands, for its mark, its box and the list. The rank says whether
// it is the person's turn (0), an agent's (1) or nobody's (2). `heard` says whether an
// agent waits for pushes here, or did since the box was opened. It is undefined without
// a connection. Nobody works on a review that has `ended`.
export function standing(
  t: Thread,
  { heard, ended }: { heard?: boolean; ended?: boolean } = {},
): { kind: Kind; text: string; rank: number } {
  const said = t.comments.filter((c) => !c.draft);
  const held = t.comments.length - said.length;
  if (!said.length)
    return {
      kind: "held",
      text: `Held${held > 1 ? ` · ${held}` : ""}`,
      rank: 1,
    };
  const at = published(t, said, heard, ended);
  if (!held) return at;
  return { ...at, kind: "held", text: `${at.text} · ${held} held` };
}
function published(
  t: Thread,
  said: Comment[],
  heard?: boolean,
  ended?: boolean,
): ReturnType<typeof standing> {
  const replied = said.at(-1)?.by === "human";
  const answered = answer(t) >= 0;
  if (t.state === "resolved") {
    const last = replied && answered ? " · You replied" : "";
    return { kind: "resolved", text: `Resolved${last}`, rank: 2 };
  }
  if (t.person_last || (replied && t.state === "open")) {
    const rank = 1;
    if (t.claimed_by && !ended)
      return {
        kind: "taken",
        text: `Taken by ${agentName(t.claimed_by)}`,
        rank,
      };
    // Only the push itself goes to who waits for pushes, and not what follows it.
    if (!said[0].push || answered)
      return { kind: "comment", text: "Sent", rank };
    const got = t.received_by;
    if (got && !ended)
      return {
        kind: "received",
        text: `Push · received by ${agentName(got)}`,
        rank,
      };
    // One that is not sent yet has no id.
    const waits = !t.id && heard;
    const next = waits
      ? " · an agent has been waiting"
      : " · for the next agent";
    const known = heard !== undefined && !ended;
    return { kind: "push", text: `Push${known ? next : ""}`, rank };
  }
  const text = {
    addressed: "Addressed",
    declined: "Declined",
    open: answered ? "Answered" : "From an agent",
  }[t.state];
  return { kind: "answered", text, rank: 0 };
}

// A comment on code the review does not hold has only its source.
export function outsideReview(t: Thread) {
  return t.original.data ? undefined : t.original.source;
}

export function place(t: Thread): Anchor {
  return outsideReview(t) ?? (t.outdated ? t.original : t.anchor).data;
}

export function moved(t: Thread) {
  return !t.outdated && describe(t.anchor.data) !== describe(t.original.data);
}

type Aimed = { anchor: Anchor; row: number };
export function commentTarget(
  viewer: Viewer,
  button: boolean,
  landed = false,
): Aimed | Promise<Aimed> {
  const selection = viewer.marked();
  const target = viewer.target(false, button);
  const page = viewer.rows.page;
  if (selection && page) {
    // The pointer can be far from it, or in a gap where there is no target.
    // Keep the blurb by the focus then, on the original side.
    const { first, end } = selectionBounds(selection);
    const row =
      !button && target && target.row >= first.row && target.row <= end
        ? target.row
        : selection.focus.row;
    return selectedRange(viewer.rows, selection).then((range) => {
      if (!range) throw Error("No source lines selected on this side.");
      const { side, lines, columns } = range;
      const path = side === "base" ? (page.previous ?? page.path) : page.path;
      const anchor: Anchor = {
        path,
        side,
        lines,
        columns,
      };
      return { anchor, row };
    });
  }
  const landing = !target && !landed && viewer.landing();
  if (landing) return landing.then(() => commentTarget(viewer, button, true));
  if (!target) throw Error("Point at a line or jump to one first.");
  const { side, path, cell, row } = target;
  const anchor: Anchor = { path, side, lines: [cell.line, cell.line] };
  return { anchor, row };
}

export function post(
  destination: Comparison,
  anchor: Anchor,
  body: string,
  push: boolean,
  previous: boolean,
  key?: string,
) {
  return request<{ thread_id: string }>("comment", {
    ...destination,
    key,
    anchor: push && previous ? { ...anchor, previous } : anchor,
    body,
    push,
  });
}
export function reply(thread_id: string, body: string) {
  return request<void>("human_reply", { thread_id, body });
}
// Without a body it is discarded.
export function edit(
  review_id: string | undefined,
  thread_id: string,
  comment: string,
  body?: string,
) {
  const change = { review_id, thread_id, comment, body };
  return request<void>("edit_held_comment", change);
}
// Where a held comment with this text is, or -1.
export const heldAt = (t: Thread | undefined, text?: string) =>
  t?.comments.map((c) => c.draft && c.body === text).lastIndexOf(true) ?? -1;
export function resolve(thread_id: string, resolved: boolean) {
  return request("resolve", { thread_id, resolved });
}

export function describe(anchor: Anchor) {
  if (!anchor) return "Whole review";
  const { lines, columns, path, side } = anchor;
  if (!lines) return path;
  const [a, b] = lines;
  return `${path} · ${side ?? "head"} ${a === b ? `line ${a}` : `lines ${a}–${b}`}${columns ? ` · ${columns.join("–")}` : ""}`;
}
