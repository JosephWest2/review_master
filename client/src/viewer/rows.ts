import {
  type Comparison,
  type Interval,
  request,
  type Side,
  type Target,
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
  changed: boolean;
}
export interface Marks {
  changes: Interval[];
  head: Interval[];
  base: Interval[];
}
interface Meta {
  language: string | null;
  lines: number;
  limit: string | null;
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
  offset: number;
  next: number | null;
  total: number;
  rows: Row[];
  marks?: Marks;
  head: Meta;
  base: Meta;
  notices: string[];
}
export interface Layout {
  layout: "unified" | "split";
  changes_only: boolean;
}
export type Query = Comparison &
  Layout &
  Pick<Target, "path" | "lines" | "base_lines"> & { source_side?: Side };
export function query(
  snapshot: Comparison,
  target: Target,
  layout: Layout,
  inComparison = false,
): Query {
  return {
    ...snapshot,
    ...layout,
    path: target.path,
    lines: target.lines,
    base_lines:
      snapshot.base_revision === undefined ||
      target.checked?.side === "base" ||
      (inComparison && snapshot.base_revision)
        ? target.base_lines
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
  readonly ready: Promise<Page>;
  page?: Page;
  constructor(
    readonly input: Query,
    private signal?: AbortSignal,
  ) {
    this.ready = this.load().then(async (page) => {
      // A small file cannot scroll its first selection to the top. Fill in
      // the preceding rows before revealing it, including during prefetch.
      if (page.offset && page.total <= 96) await this.load(0);
      this.page = page;
      return page;
    });
  }
  private load(offset?: number) {
    const page =
      offset === undefined
        ? this.links.open(this.input, this.signal)
        : request<Page>(
            "file_rows",
            {
              ...this.input,
              offset,
              limit: Rows.pageSize,
            },
            this.signal,
          );
    return page.then((value) => {
      value.rows.forEach((row, i) => {
        this.data.set(value.offset + i, row);
        if (row.head) this.offsets.head.set(row.head.line, value.offset + i);
        if (row.base) this.offsets.base.set(row.base.line, value.offset + i);
      });
      return value;
    });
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
  // A read-ahead can start two pages away and fill one more page.
  // Keep that entire span so the next frame won't request part of it again.
  private viewport?: Interval;
  trim(viewport?: Interval) {
    const side = this.input.source_side;
    if (!side) return;
    if (viewport) this.viewport = viewport;
    if (
      !this.viewport ||
      this.pending.size ||
      this.data.size < 8 * Rows.pageSize
    )
      return;
    const [first, end] = this.viewport;
    const keep = 3 * Rows.pageSize;
    for (const [i, row] of this.data) {
      if (i >= first - keep && i < end + keep) continue;
      this.data.delete(i);
      const cell = row[side];
      if (cell) this.offsets[side].delete(cell.line);
    }
  }
  loaded(side: Side, line: number) {
    return this.offsets[side].get(line);
  }
  // A jump needs the actual text for wrapping and panel placement. A
  // marker only needs its row number, so keep locate cheap for markers.
  async destination(side: Side, line: number) {
    const row = await this.locate(side, line);
    if (row !== undefined && !this.data.has(row))
      await this.ensure(row - Rows.pageSize / 2, row + 1);
    return row;
  }
  async locate(side: Side, line: number) {
    const local = this.loaded(side, line);
    if (local !== undefined) return local;
    const page = await request<Page>(
      "file_rows",
      {
        ...this.input,
        lines: undefined,
        base_lines: undefined,
        [side === "head" ? "lines" : "base_lines"]: [[line, line]],
        limit: 1,
      },
      this.signal,
    );
    return page.rows[0]?.[side]?.selected ? page.offset : undefined;
  }
}
