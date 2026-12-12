import type { Interval, Side } from "../api";
import type { Command } from "../commands";
import type { Position } from "../navigation";
import type { Hit } from "../searchStream";
import type { Marker } from "./markers";
import { type Cell, Rows } from "./rows";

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
  // A unified keyboard selection can start on a row still in flight.
  pendingSide?: Promise<Side>;
}
export interface CodeTarget extends Point {
  cell: Cell;
  path: string;
  selection?: Selection;
}
export interface Viewer {
  rows: Rows;
  rect(row: number): DOMRect;
  markers(marks: Marker[]): void;
  matches(hits: Hit[], selected?: Hit): void;
  commands(): Command[];
  target(): CodeTarget | undefined;
  selected(): Selection | undefined;
  position(): Position | undefined;
  jump(row: number, side?: Side, column?: number): void;
  focus(): void;
  change(direction: number): void;
  destroy(): void;
}
export function ordered({ anchor, focus }: Selection) {
  return anchor.row < focus.row ||
    (anchor.row === focus.row && anchor.column <= focus.column)
    ? [anchor, focus]
    : [focus, anchor];
}
// Point columns are exclusive at the end. Stopping at column one includes
// the previous newline, but none of the line under that final caret.
export function selectionBounds(selection: Selection) {
  const [first, last] = ordered(selection);
  const end = !selection.whole && last.column === 1 ? last.row - 1 : last.row;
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

function continuous(rows: Rows, side: Side, line: number) {
  return new Rows({
    ...rows.input,
    changes_only: false,
    lines: undefined,
    base_lines: undefined,
    [side === "base" ? "base_lines" : "lines"]: [[line, line]],
  });
}

// Resolve display bounds to the first and last source cells on the chosen
// side. A gap has no cell, while an unloaded row has no data at all.
// Only copy needs the intervening pages. Comments use the source line numbers.
export async function selectedRange(rows: Rows, selection: Selection) {
  const { first: a, last: b, end } = selectionBounds(selection);
  const side = selection.pendingSide
    ? await selection.pendingSide
    : selection.anchor.side;
  const whole = selection.whole;
  async function edge(row: number, direction: 1 | -1) {
    for (; row >= a.row && row <= end; row += direction) {
      if (!rows.data.has(row)) {
        // Rows load forwards. Scan a page at a time even when walking back.
        const from =
          direction === 1 ? row : Math.max(a.row, row + 1 - Rows.pageSize);
        await rows.ensure(from, row + 1);
      }
      const cell = rows.data.get(row)?.[side];
      if (cell) return { row, cell };
    }
  }
  const [first, last] = await Promise.all([edge(a.row, 1), edge(end, -1)]);
  if (!first || !last) return;
  // At the start of a hunk, the preceding source line can be hidden.
  // Its final scalar boundary represents the complete line ending.
  let final = last.cell;
  if (end !== b.row && rows.input.changes_only) {
    await rows.ensure(b.row, b.row + 1);
    const next = rows.data.get(b.row)?.[side];
    if (next && next.line > final.line + 1) {
      const source = continuous(rows, side, next.line - 1);
      const previous = (await source.ready).rows[0]?.[side];
      if (previous?.line !== next.line - 1)
        throw Error("Cannot locate the end of the selection.");
      final = previous;
    }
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
  const { side, lines, columns } = range;
  let { start, end } = range;
  // Recover context hidden between hunks in the continuous layout.
  if (rows.input.changes_only && lines[0] < lines[1]) {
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
