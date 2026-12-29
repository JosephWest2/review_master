import { type Comparison, type Interval, request, type Side } from "../api";
import type { Peeked } from "../Follow";
import { peekLine } from "../viewer/selection";
import { selectedRange, selectionBounds, type Viewer } from "../viewer/target";

export type Anchor = {
  path: string;
  exploration_id?: string;
  // Head, if an agent leaves it out.
  side?: Side;
  lines?: Interval;
  columns?: Interval;
} | null;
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
  claimed_by: string | null;
  addressed_in: number | null;
  outdated: boolean;
  original: Location;
  anchor: Location;
  comments: Comment[];
  intent?: string; // Legacy display only.
}

export function answer(t: Thread) {
  return t.comments.findIndex((c, i) => i > 0 && c.by === "agent" && !c.draft);
}

// What a list says of a thread, and whether it is the person's turn (0), an
// agent's (1) or nobody's (2). A state counts more than who spoke last, because an
// agent can mark a thread without a word.
export function standing(t: Thread) {
  const said = t.comments.filter((c) => !c.draft);
  const mine = said.at(-1)?.by === "human";
  if (!said.length) return { text: "Held", rank: 1 };
  if (t.state !== "open") {
    const [first, ...rest] = t.state;
    const last = mine && answer(t) >= 0 ? " · You replied" : "";
    return {
      text: first.toUpperCase() + rest.join("") + last,
      rank: t.state === "resolved" ? 2 : 0,
    };
  }
  if (mine) return { text: "Waiting", rank: 1 };
  return { text: answer(t) < 0 ? "No answer" : "Answered", rank: 0 };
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

// Peek uses a browser selection over syntax spans, separate from the viewer.
// Read both ends in source columns. Chrome puts the start of a line in its
// number, so a point there has no code before it.
export function peekAnchor(viewer: Viewer, peeked?: Peeked): Anchor {
  const source = viewer.referenceSelection();
  return rangeAnchor(source.peek) ?? peekLine(source, peeked) ?? null;
}
export function rangeAnchor(range?: Range): Anchor {
  if (!range) return null;
  const peek = document.querySelector<HTMLElement>(".peek");
  if (!peek || !range.intersectsNode(peek)) return null;
  const { path, side } = peek.dataset;
  function edge(node: Node, offset: number) {
    const element = node instanceof Element ? node : node.parentElement;
    const row = element?.closest<HTMLElement>(".excerpt [data-line]");
    const code = row?.querySelector("code");
    if (!row || !code || !peek?.contains(row)) return;
    const prefix = document.createRange();
    prefix.setStart(code, 0);
    prefix.setEnd(node, offset);
    return {
      row,
      line: Number(row.dataset.line),
      length: [...prefix.toString()].length,
    };
  }
  const first = edge(range.startContainer, range.startOffset);
  let last = edge(range.endContainer, range.endOffset);
  // A triple click on the last row ends the selection past the excerpt.
  const rest = peek.querySelector(".excerptLines")?.lastElementChild;
  if (first && !last && rest && range.intersectsNode(rest))
    last = edge(rest, rest.childNodes.length);
  // The start of a line leaves that line out, but includes the ending before it.
  if (first && last && !last.length && last.line > first.line) {
    const row = last.row.previousElementSibling;
    last = row ? edge(row, row.childNodes.length) : undefined;
    if (last) last.length++;
  }
  if (
    !path ||
    (side !== "base" && side !== "head") ||
    !first?.line ||
    !last?.line ||
    !last.length
  )
    throw Error("Start and end the selection inside Peek’s code.");
  return {
    path,
    side,
    lines: [first.line, last.line],
    columns: [first.length + 1, last.length],
  };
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
) {
  return request<{ thread_id: string }>("comment", {
    ...destination,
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
