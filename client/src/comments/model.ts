import {
  type Interval,
  type ListDestination,
  request,
  type Side,
} from "../api";
import { ordered, type Viewer } from "../viewer/target";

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
}
interface Location {
  data: Anchor;
  summary: string;
  quote?: string;
}
export interface Thread {
  id: string;
  revision: number;
  state: "open" | "resolved" | "addressed" | "declined";
  claimed_by: string | null;
  addressed_in: number | null;
  outdated: boolean;
  original: Location;
  anchor: Location;
  comments: Comment[];
  intent?: string; // Legacy display only.
}

export function commentTarget(viewer: Viewer) {
  const target = viewer.target();
  if (!target) throw Error("Point at a line or jump to one first.");
  const { side, path, selection, cell, row } = target;
  const anchor: NonNullable<Anchor> = {
    path,
    side,
    lines: [cell.line, cell.line],
  };
  if (selection) {
    const { data, page } = viewer.rows;
    const [a, b] = ordered(selection);
    const at = (i: number) => data.get(i)?.[side];
    const first =
      at(a.row)?.line ?? (a.row === 0 && selection.whole ? 1 : undefined);
    let last =
      at(b.row)?.line ??
      (selection.whole && b.row === Number(page?.total) - 1
        ? page?.[side].lines
        : undefined);
    if (!selection.whole) {
      let end = b.column - 1;
      if (!end) {
        let i = b.row - 1;
        while (i >= a.row && data.has(i) && !at(i)) i--;
        const previous = at(i);
        if (!previous) throw Error("The selection is still loading.");
        last = previous.line;
        end = Array.from(previous.text).length + 1;
      }
      anchor.columns = [a.column, end];
    }
    if (!first || !last) throw Error("The selection is still loading.");
    anchor.lines = [first, last];
  }
  return { anchor, row };
}

export function post(
  destination: ListDestination,
  anchor: Anchor,
  body: string,
) {
  return request<{ thread_id: string }>("comment", {
    ...destination,
    anchor,
    body,
  });
}
export function reply(thread_id: string, body: string) {
  return request("human_reply", { thread_id, body });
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
