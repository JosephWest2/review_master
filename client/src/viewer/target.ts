import type { Interval, Side } from "../api";
import type { Command } from "../commands";
import type { Place, Position } from "../navigation";
import type { Hit } from "../searchStream";
import type { Marker } from "./markers";
import { type Cell, type Page, Rows } from "./rows";

// Columns are one-based Unicode scalar boundaries. The end is exclusive.
// Whole-line selections include the final line ending, if there is one.
export interface Point {
  row: number;
  side: Side;
  column: number;
}
export interface Selection {
  anchor: Point;
  focus: Point;
  whole: boolean;
  clicked?: boolean;
  // A unified keyboard selection can start on a row still in flight.
  pendingSide?: Promise<Side>;
}
export interface CodeTarget extends Point {
  cell: Cell;
  path: string;
  selection?: Selection;
}
// Transfer a visible preview to the result list without keeping a Range
// (and the old file's source nodes) in navigation history.
export interface Preview {
  element: HTMLElement;
  box: DOMRect;
}
// The code is there twice while the second pane is open.
export type Pane = "main" | "second";
// A name a list was opened from, in the file it was opened in.
export interface Source {
  // The main one, if it says nothing.
  pane?: "second";
  path: string;
  side: Side;
  line: number;
  columns: Interval;
}
export interface CommandTarget {
  row?: HTMLElement;
  selection?: Selection;
  clicked?: boolean;
  // The keys went to a name, which is in view.
  named?: boolean;
}
export interface Viewer {
  commandTarget(rows?: boolean): CommandTarget;
  // Lets go of what is marked.
  clearMark(): void;
  rows: Rows;
  restoreName(side: Side, line: number, column: number): boolean;
  takePreview(column: number): Preview | undefined;
  holdPreview(sources: Source[]): void;
  rect(row: number, columns?: Interval): DOMRect;
  // How far a side's code is drawn scrolled sideways.
  across(side: Side): number;
  // The place the cursor last went to, to measure again with nameRect.
  destination(): Source | undefined;
  // How far the code is scrolled past the start of these lines, while all of
  // them are in view.
  inView(side: Side, first: number, last?: number): number | undefined;
  // Where that name is now, also above or below the visible rows.
  nameRect(source: Source): DOMRect | undefined;
  // Where its line is in the scrolled content, and its text while painted.
  lineAt(source: Source): { top: number; bottom: number } | undefined;
  revealBetween(top: number, bottom: number): void;
  signatureDelay(ms: number | undefined): void;
  markers(marks: Marker[]): void;
  oldLines(row: number): number[];
  // Shows other listed ranges in the same rows.
  ranges(marks: Page["marks"], current?: Place["pointed"]): void;
  matches(hits: Hit[], selected?: Hit): void;
  commands(): Command[];
  target(hover?: boolean, button?: boolean): CodeTarget | undefined;
  // While the rows of a jump are on their way, when they are there.
  landing(): Promise<void> | undefined;
  selected(): Selection | undefined;
  marked(): Selection | undefined;
  // Whether text is marked, also where it was scrolled out of view.
  marks(): boolean;
  referenceSelection(): {
    selection: Selection;
    highlighted: boolean;
  };
  position(): Position | undefined;
  // The first and last line of the new file on screen.
  seen(): Interval | undefined;
  // The place on screen in another version of the file, where those lines begin at
  // `kept`, and where a line on screen is there. None if a row on screen would
  // change or move.
  carried(
    next: Rows,
    seen: Interval,
    kept: number,
  ):
    | {
        position: Position;
        line(side: Side, line?: number): number | undefined;
      }
    | undefined;
  context(refresh: () => void): object;
  open(at: NonNullable<Position["active"]>): Promise<void>;
  jump(row: number, side?: Side, column?: number, lastColumn?: number): void;
  focus(): void;
  // Whether there was one. Past the last it goes round, unless told not to.
  // The line it starts from can count too.
  change(
    direction: number,
    round?: boolean,
    opening?: boolean,
    inclusive?: boolean,
  ): boolean;
  destroy(): void;
}
export function ordered({ anchor, focus }: Selection) {
  return anchor.row < focus.row ||
    (anchor.row === focus.row && anchor.column <= focus.column)
    ? [anchor, focus]
    : [focus, anchor];
}
// Both native ranges and viewer selections end at an exclusive caret.
// At offset zero the preceding newline belongs to the previous row.
export function coveredRows(
  first: number,
  last: number,
  endOffset: number,
): Interval {
  return [first, endOffset === 0 ? last - 1 : last];
}
export function selectionBounds(selection: Selection) {
  const [first, last] = ordered(selection);
  const [, end] = coveredRows(
    first.row,
    last.row,
    selection.whole ? 1 : last.column - 1,
  );
  return { first, last, end };
}
export function units(text: string, column: number) {
  let index = 0;
  for (const ch of text) {
    if (--column <= 0) break;
    index += ch.length;
  }
  return index;
}

// Changes only leaves out lines between hunks. New only leaves out the old
// lines between open runs.
function hasGaps({ input }: Rows, side: Side) {
  return input.changes_only || openRuns({ input }, side);
}

// The old lines on screen in New only. A selection covers just these.
const openRuns = ({ input }: Pick<Rows, "input">, side: Side) =>
  input.layout === "new" && side === "base";

function continuous(rows: Rows, side: Side, line: number) {
  return new Rows({
    ...rows.input,
    layout: "unified",
    changes_only: false,
    lines: undefined,
    base_lines: undefined,
    [side === "base" ? "base_lines" : "lines"]: [[line, line]],
  });
}

type Edge = { row: number; cell: Cell } | undefined;

// Skip gaps on the selected side. Only an unloaded row needs a request.
function sourceEdge(
  rows: Rows,
  side: Side,
  start: number,
  end: number,
  direction: 1 | -1,
  row = direction === 1 ? start : end,
): Edge | Promise<Edge> {
  for (; row >= start && row <= end; row += direction) {
    const data = rows.data.get(row);
    if (!data) {
      // Rows load forwards. Scan a page at a time even when walking back.
      const from =
        direction === 1 ? row : Math.max(start, row + 1 - Rows.pageSize);
      return rows
        .ensure(from, row + 1)
        .then(() => sourceEdge(rows, side, start, end, direction, row));
    }
    const cell = data[side];
    if (cell) return { row, cell };
  }
}

// The first line that a selection covers, which can still have to be read.
export function firstMarked(rows: Rows, selection: Selection) {
  const { first, end } = selectionBounds(selection);
  return sourceEdge(rows, selection.anchor.side, first.row, end, 1);
}

// The first and last cells of a selection, for the reader and for agents.
// A caret at the start of a line after a hunk also covers the hidden lines
// before it. Old lines that New only leaves out are not selected.
function selectedEdges(rows: Rows, side: Side, selection: Selection) {
  const { first: a, last: b, end } = selectionBounds(selection);
  const first = sourceEdge(rows, side, a.row, end, 1);
  const last = sourceEdge(rows, side, a.row, end, -1);
  const caret =
    end !== b.row && !openRuns(rows, side)
      ? sourceEdge(rows, side, b.row, b.row, 1)
      : undefined;
  if (
    first instanceof Promise ||
    last instanceof Promise ||
    caret instanceof Promise
  )
    return Promise.all([first, last, caret]);
  return first && last && { first, last, caret };
}

// Context uses exclusive carets.
export function selectionContext(rows: Rows, page: Page, selection: Selection) {
  if (selection.pendingSide) return selection.pendingSide;
  const { first: a, last: b } = selectionBounds(selection);
  const { whole } = selection;
  const side = selection.anchor.side;
  if (!whole && a.row === b.row && a.column === b.column) return null;
  if (!page[side].lines) return null;
  if (
    whole &&
    !hasGaps(rows, side) &&
    a.row === 0 &&
    b.row === page.total - 1
  ) {
    const line = page[side].lines;
    return {
      side,
      whole,
      start: { line: 1, column: 1 },
      end: { line, column: 1 },
    };
  }
  const edges = selectedEdges(rows, side, selection);
  if (edges instanceof Promise) return edges;
  if (!edges) return null;
  const { first, last, caret } = edges;
  const start = {
    line: first.cell.line,
    column: whole || first.row !== a.row ? 1 : a.column,
  };
  const finish = { line: last.cell.line, column: whole ? 1 : b.column };
  if (caret) finish.line = caret.cell.line;
  else if (!whole && last.row !== b.row) {
    if (last.cell.ending) {
      finish.line++;
      finish.column = 1;
    } else finish.column = Array.from(last.cell.text).length + 1;
  }
  if (!whole && start.line === finish.line && start.column === finish.column)
    return null;
  return { side, whole, start, end: finish };
}

// Only copy needs the intervening pages. Comments use the source line numbers.
export async function selectedRange(rows: Rows, selection: Selection) {
  const { first: a, last: b } = selectionBounds(selection);
  const side = selection.pendingSide
    ? await selection.pendingSide
    : selection.anchor.side;
  const whole = selection.whole;
  let edges = selectedEdges(rows, side, selection);
  while (edges instanceof Promise) {
    await edges;
    edges = selectedEdges(rows, side, selection);
  }
  if (!edges) return;
  const { first, last, caret } = edges;
  // At the start of a hunk, the preceding source line can be hidden.
  // Its final scalar boundary represents the complete line ending.
  let final = last.cell;
  if (caret && caret.cell.line > final.line + 1) {
    const line = caret.cell.line - 1;
    const source = continuous(rows, side, line);
    const previous = (await source.ready).rows[0]?.[side];
    if (previous?.line !== line)
      throw Error("Cannot locate the end of the selection.");
    final = previous;
  }
  const lines: Interval = [first.cell.line, final.line];
  const columns: Interval | undefined = whole
    ? undefined
    : [
        first.row === a.row ? a.column : 1,
        last.row === b.row ? b.column - 1 : Array.from(final.text).length + 1,
      ];
  return {
    side,
    lines,
    columns,
    start: first.row,
    end: last.row,
    ending: whole || last.row !== b.row,
  };
}

export async function selectedText(
  rows: Rows,
  selection: Selection,
): Promise<string> {
  const range = await selectedRange(rows, selection);
  if (!range) return "";
  return rangeText(rows, range, openRuns(rows, range.side));
}

export async function rangeText(
  rows: Rows,
  range: NonNullable<Awaited<ReturnType<typeof selectedRange>>>,
  shown = false,
) {
  const { side, lines, columns } = range;
  let { start, end } = range;
  // Recover context hidden between hunks in the continuous layout.
  if (!shown && hasGaps(rows, side) && lines[0] < lines[1]) {
    rows = continuous(rows, side, lines[0]);
    start = (await rows.ready).offset;
    const final = await rows.locate(side, lines[1]);
    if (final === undefined)
      throw Error("Cannot locate the end of the selection.");
    end = final;
  }
  await rows.ensure(start, end + 1);
  let text = "";
  for (let i = start; i <= end; i++) {
    const cell = rows.data.get(i)?.[side];
    if (!cell) continue;
    const from = columns && i === start ? units(cell.text, columns[0]) : 0;
    const to =
      columns && i === end
        ? units(cell.text, columns[1] + 1)
        : cell.text.length;
    text += cell.text.slice(from, to);
    if (i !== end || range.ending) text += cell.ending;
  }
  return text;
}
