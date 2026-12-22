import { type Comparison, type Interval, request, type Side } from "../api";
import { selectedRange, type Viewer } from "../viewer/target";

export type Anchor = {
  path: string;
  side: Side;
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

export function commentTarget(viewer: Viewer, selection = viewer.selected()) {
  const target = viewer.target();
  const page = viewer.rows.page;
  if (selection && page) {
    // A whole-line selection can end in a gap where there is no point
    // target. Keep the blurb by the focus, on the original side.
    const row = target?.row ?? selection.focus.row;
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
) {
  return request<{ thread_id: string }>("comment", {
    ...destination,
    anchor,
    body,
    push,
  });
}
export function reply(thread_id: string, body: string) {
  return request<void>("human_reply", { thread_id, body });
}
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
