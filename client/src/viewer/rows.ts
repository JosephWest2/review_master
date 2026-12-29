import {
  type Comparison,
  type Interval,
  present,
  request,
  type Side,
  type Target,
  transient,
} from "../api";
import { FileLinks } from "./links";
export type Token = [number, number, string];
export interface Cell {
  line: number;
  text: string;
  ending: string;
  tokens: Token[];
  words?: Interval[];
  selected: boolean;
}
export interface Row {
  head: Cell | null;
  base: Cell | null;
  head_anchor?: number;
  // The old line of an unchanged line, where New only leaves it out.
  kept?: number;
  // The unchanged lines, by their old numbers, that Changes only leaves out
  // here, or shows below. The row has no line of its own.
  left_out?: Interval;
  // The first and last old line of a run of removed lines counted here.
  removed_before?: Interval;
  removed_after?: Interval;
  changed: boolean;
}
export interface Marks {
  changes: Interval[];
  // The row that a step goes to in each: its first new line, if it has any.
  steps: number[];
  head: Interval[];
  base: Interval[];
  // The widest line of each side in columns, for each tab width from 1.
  columns: Record<Side, number[]>;
  // The longest sign that counts removed lines, in characters.
  sign: number;
}
// The old line of a line that is in both files.
export const unchanged = (row?: Row) =>
  row?.kept ?? (row?.head && !row.changed ? row.base?.line : undefined);
// The runs of removed lines to show in New only, and of unchanged ones in Changes
// only, each as its old lines. A run with any of its kind is open, so it stays so
// while the new file changes around it or in it. They count only in the old file
// they were read from.
export interface Opened {
  base?: string;
  removed: Interval[];
  unchanged: Interval[];
}
export type Kind = "removed" | "unchanged";
export const none: Opened = { removed: [], unchanged: [] };
export const overlaps = ([a, b]: Interval, [c, d]: Interval) =>
  a <= d && c <= b;
export const length = ([first, last]: Interval) => last - first + 1;
// Lines that are left out. They are, or would be, the rows from `row` on.
export interface Run {
  kind: Kind;
  first: number;
  row: number;
  count: number;
  open: boolean;
}
export const linesOf = ({ first, count }: Run): Interval => [
  first,
  first + count - 1,
];
// Where a line is. One that is left out has the row of its new version, or the
// one that counts the removed or unchanged lines.
export interface Found {
  row: number;
  old?: "replaced" | "removed" | "unchanged";
}
interface Meta {
  language: string | null;
  lines: number;
  limit: string | null;
  // What colours a file that has no grammar. Its colours take longer than a
  // first paint may, so its rows can come without them.
  syntax?: { name: string; pending: boolean; limit: string | null } | null;
}
export type FileStatus = "Added" | "Deleted" | "Modified" | "Renamed" | null;
export interface FileInfo {
  path: string;
  previous: string | null;
  status: FileStatus;
  before: { id: string; size: number; mode: number } | null;
  after: { id: string; size: number; mode: number } | null;
}
export interface Page extends FileInfo {
  comparison: boolean;
  // The daemon has the pending colours in hand.
  colouring?: boolean;
  offset: number;
  next: number | null;
  total: number;
  rows: Row[];
  marks?: Marks;
  removed?: Interval[];
  located?: Record<Side, (Found | null)[]>;
  head: Meta;
  base: Meta;
  notices: string[];
  // Why the file has no rows.
  reason?: string;
}
export interface Layout {
  // `head` and `base` have one side of the file and nothing of the other.
  layout: "unified" | "split" | "new" | Side;
  changes_only: boolean;
  // The unchanged lines that Changes only shows on each side of a change.
  context?: number;
}
export type Query = Comparison &
  Layout &
  Pick<Target, "path" | "lines" | "base_lines"> & { expanded?: Opened };
export function query(
  snapshot: Comparison,
  target: Target,
  layout: Layout,
  inComparison = false,
): Query {
  const { lines, base_lines } = present(target);
  return {
    ...snapshot,
    ...layout,
    path: target.path,
    lines,
    base_lines:
      snapshot.base_revision === undefined ||
      target.checked?.side === "base" ||
      (inComparison && snapshot.base_revision)
        ? base_lines
        : undefined,
  };
}

// The first page can begin anywhere, including at the end of the file.
// Offsets are display rows, so never infer a page boundary from a line number.
export class Rows {
  static readonly pageSize = 384;
  private offsets = {
    head: new Map<number, number>(),
    base: new Map<number, number>(),
  };
  readonly links = new FileLinks();
  readonly data = new Map<number, Row>();
  private pending = new Map<number, Promise<Page>>();
  // Pages that came before the colours of their file.
  readonly plain = new Set<Page>();
  readonly ready: Promise<Page>;
  page?: Page;
  constructor(readonly input: Query) {
    this.ready = this.load().then(async (page) => {
      // A small file cannot scroll its first selection to the top. Fill in
      // the preceding rows before revealing it, including during prefetch. What
      // a changed selection replaced shows above it too.
      const at = page.offset;
      const [block] =
        page.marks?.changes.find(([first, last]) => first < at && at <= last) ??
        [];
      if (at && page.total <= 96) await this.load(0);
      else if (block !== undefined && at - block < 100) await this.load(block);
      this.page = page;
      return page;
    });
  }
  private load(offset?: number) {
    const page =
      offset === undefined
        ? this.links.open(this.input)
        : request<Page>("file_rows", {
            ...this.input,
            offset,
            limit: Rows.pageSize,
          });
    return page.then((value) => {
      value.rows.forEach((row, i) => {
        this.data.set(value.offset + i, row);
        if (row.head) this.offsets.head.set(row.head.line, value.offset + i);
        if (row.base) this.offsets.base.set(row.base.line, value.offset + i);
      });
      if (value.head.syntax?.pending || value.base.syntax?.pending)
        this.plain.add(value);
      return value;
    });
  }
  // Whether the colours came, will soon, or cannot for now.
  async colour(page: Page, signal: AbortSignal) {
    const late = await request<Page>(
      "file_rows",
      {
        ...this.input,
        offset: page.offset,
        limit: page.rows.length,
        colour: true,
      },
      signal,
    ).catch((error) => {
      if (!transient(error)) throw error;
    });
    if (!late) return "failed";
    const { rows, head, base } = late;
    if (head.syntax?.pending || base.syntax?.pending)
      return late.colouring ? "soon" : "failed";
    for (const to of [page, this.page]) {
      if (!to) continue;
      to.head.syntax = head.syntax;
      to.base.syntax = base.syntax;
    }
    page.rows.forEach((row, i) => {
      if (row.head) row.head.tokens = rows[i]?.head?.tokens ?? [];
      if (row.base) row.base.tokens = rows[i]?.base?.tokens ?? [];
    });
    this.plain.delete(page);
    return "done";
  }
  // The runs open here. None are, once the old file is another one.
  get open(): Opened {
    const { expanded } = this.input;
    return expanded?.base === this.page?.before?.id ? (expanded ?? none) : none;
  }
  isOpen(kind: Kind, lines: Interval) {
    return this.open[kind].some((run) => overlaps(run, lines));
  }
  // The runs a click on this row opens or folds. Those around the last new
  // line share one count when folded, so they also fold together.
  runs(row: number): Run[] {
    const runs = this.counted(row);
    const { removed = [], total = 0, base } = this.page ?? {};
    // An unchanged line follows every run but one at the end of the file.
    const [before, after] = removed.slice(-2);
    if (!before || !after || after[1] !== base?.lines) return runs;
    if (after[0] !== before[1] + 2) return runs;
    const end = total - length(after);
    const both = [
      { first: before[0], row: end - 1 - length(before), lines: before },
      { first: after[0], row: end, lines: after },
    ].map((run) => ({
      ...run,
      kind: "removed" as const,
      count: length(run.lines),
      open: true,
    }));
    return runs.some((r) => both.some((b) => b.first === r.first))
      ? both
      : runs;
  }
  // The runs counted on a row, or the open run it is part of.
  private counted(row: number): Run[] {
    const data = this.data.get(row);
    if (!data) return [];
    const { head, base, left_out, removed_before, removed_after } = data;
    if (left_out) {
      const [first] = left_out;
      const kind = "unchanged";
      const open = this.isOpen(kind, left_out);
      return [{ kind, first, row: row + 1, count: length(left_out), open }];
    }
    const old = base?.line ?? data.kept ?? 0;
    const shown = this.page?.removed?.find(([a, b]) => a <= old && old <= b);
    if (shown) {
      const [first] = shown;
      const count = length(shown);
      const kind = unchanged(data) ? "unchanged" : "removed";
      return [{ kind, first, row: row - old + first, count, open: true }];
    }
    // The line below the row that stands for others shows them too, or the one
    // above it at the end of the file.
    const last = row + 2 === this.page?.total;
    for (const near of last ? [row - 1, row + 1] : [row - 1])
      if (this.data.get(near)?.left_out) return this.counted(near);
    const runs: Run[] = [];
    const add = (lines: Interval | undefined, at: number) => {
      if (!head || !lines) return;
      const [first] = lines;
      const kind = "removed";
      const open = this.isOpen(kind, lines);
      runs.push({ kind, first, row: at, count: length(lines), open });
    };
    add(removed_before, row);
    add(removed_after, row + 1);
    return runs;
  }
  // The first lines of a folded run, without opening it.
  async preview(run: Run, limit: number) {
    const page = await request<Page>("file_rows", {
      ...this.input,
      expanded: {
        ...this.open,
        base: this.page?.before?.id,
        [run.kind]: [...this.open[run.kind], linesOf(run)],
      },
      offset: run.row,
      limit: Math.min(run.count, limit),
    });
    return page.rows;
  }
  async ensure(first: number, end: number) {
    const { total } = await this.ready;
    for (let i = Math.max(0, first); i < Math.min(total, end); ) {
      if (this.data.has(i)) {
        i++;
        continue;
      }
      let loading = this.pending.get(i);
      if (!loading) {
        const key = i;
        loading = this.load(i).finally(() => this.pending.delete(key));
        this.pending.set(key, loading);
      }
      const page = await loading;
      i = page.next ?? total;
    }
  }
  loaded(side: Side, line: number) {
    return this.offsets[side].get(line);
  }
  // The row with this line, if it is loaded.
  at(side: Side, line: number) {
    const row = this.loaded(side, line);
    return row === undefined ? undefined : this.data.get(row);
  }
  // A jump needs the actual text for wrapping and panel placement. A
  // marker only needs its row number, so keep locate cheap for markers.
  async destination(side: Side, line: number) {
    const row = await this.locate(side, line);
    if (row !== undefined && !this.data.has(row))
      await this.ensure(row - Rows.pageSize / 2, row + 1);
    return row;
  }
  // Where all of these lines are, with one request for those not loaded.
  async find(lines: { side: Side; line: number }[]) {
    const wanted: Record<Side, number[]> = { head: [], base: [] };
    for (const { side, line } of lines)
      if (this.loaded(side, line) === undefined) wanted[side].push(line);
    const { located } =
      wanted.head.length || wanted.base.length
        ? await request<Page>("file_rows", {
            ...this.input,
            lines: undefined,
            base_lines: undefined,
            locate: wanted,
            offset: 0,
            limit: 1,
          })
        : {};
    return lines.map(({ side, line }): Found | undefined => {
      const at = wanted[side].indexOf(line);
      if (at >= 0) return located?.[side][at] ?? undefined;
      const row = this.loaded(side, line);
      return row === undefined ? undefined : { row };
    });
  }
  // The first of these lines that the layout shows.
  async locate(side: Side, line: number, last = line) {
    const { layout, expanded } = this.input;
    if (layout === "new" && side === "base" && !expanded) return;
    const local = this.loaded(side, line);
    if (local !== undefined) return local;
    const page = await request<Page>("file_rows", {
      ...this.input,
      lines: undefined,
      base_lines: undefined,
      [side === "head" ? "lines" : "base_lines"]: [[line, last]],
      limit: 1,
    });
    return page.rows[0]?.[side]?.selected ? page.offset : undefined;
  }
}

// Asks until the daemon answers, and tells of a failure once. What was told goes
// when the answer comes, or when nobody waits for it any more. Whether it came.
export async function answered(
  ask: () => Promise<unknown>,
  signal: AbortSignal,
  fail: (e: unknown) => unknown,
) {
  let told: unknown;
  for (let wait = 250; !signal.aborted; wait = Math.min(2000, 2 * wait)) {
    try {
      await ask();
      if (typeof told === "function") told();
      return !signal.aborted;
    } catch (e) {
      if (signal.aborted) break;
      if (!transient(e)) {
        fail(e);
        break;
      }
      told ??= fail(e);
      await new Promise((resolve) => setTimeout(resolve, wait));
    }
  }
  if (signal.aborted && typeof told === "function") told();
  return false;
}

// Asks for the colours that come after the text, for each page as it loads.
export function colouring(
  rows: Rows,
  signal: AbortSignal,
  paint: (page: Page) => void,
) {
  let running = false;
  return async () => {
    if (running) return;
    running = true;
    const wait = { soon: 100, failed: 5000 };
    const most = { soon: 1000, failed: 300_000 };
    try {
      // This includes pages that load in the meantime.
      for (const page of rows.plain) {
        // The requests are short, because a browser has few connections and
        // the text of a file may need one.
        for (;;) {
          const state = await rows.colour(page, signal);
          if (signal.aborted) return;
          if (state === "done") break;
          await new Promise((resolve) => setTimeout(resolve, wait[state]));
          if (signal.aborted) return;
          const next = wait[state] * (state === "soon" ? 1.25 : 2);
          wait[state] = Math.min(next, most[state]);
        }
        paint(page);
      }
    } catch {
      // The code stays plain. The next page or visit asks again.
    } finally {
      running = false;
    }
  };
}
