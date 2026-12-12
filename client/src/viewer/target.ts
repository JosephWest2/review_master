import type { Side } from "../api";
import type { Command } from "../commands";
import type { Position } from "../navigation";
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
  commands(): Command[];
  target(): CodeTarget | undefined;
  position(): Position | undefined;
  jump(row: number, side?: Side): void;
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
export function units(text: string, column: number) {
  let index = 0;
  for (const ch of text) {
    if (--column <= 0) break;
    index += ch.length;
  }
  return index;
}

export async function selectedText(
  rows: Rows,
  selection: Selection,
): Promise<string> {
  const [first, last] = ordered(selection);
  const side = (await selection.pendingSide) ?? selection.anchor.side;
  await rows.ensure(first.row, last.row + 1);
  // Changes only hides context between hunks. Map the two endpoints back
  // to the continuous layout on the same side before copying that span.
  if (rows.input.changes_only && first.row < last.row) {
    let a = first.row,
      b = last.row;
    while (a <= b && !rows.data.get(a)?.[side]) a++;
    while (b >= a && !rows.data.get(b)?.[side]) b--;
    const start = rows.data.get(a)?.[side],
      end = rows.data.get(b)?.[side];
    if (!start || !end) return "";
    const source = new Rows({
      ...rows.input,
      changes_only: false,
      lines: undefined,
      base_lines: undefined,
      [side === "base" ? "base_lines" : "lines"]: [[start.line, start.line]],
    });
    const page = await source.ready;
    const final = await source.locate(side, end.line);
    if (final === undefined)
      throw Error("Cannot locate the end of the selection.");
    const text = await selectedText(source, {
      anchor: {
        row: page.offset,
        side,
        column: a === first.row ? first.column : 1,
      },
      focus: {
        row: final,
        side,
        column: b === last.row ? last.column : Array.from(end.text).length + 1,
      },
      whole: selection.whole,
    });
    return text + (!selection.whole && b !== last.row ? end.ending : "");
  }
  let text = "";
  for (let i = first.row; i <= last.row; i++) {
    const cell = rows.data.get(i)?.[side];
    if (!cell) continue;
    const from =
      !selection.whole && i === first.row ? units(cell.text, first.column) : 0;
    const to =
      !selection.whole && i === last.row
        ? units(cell.text, last.column)
        : cell.text.length;
    text += cell.text.slice(from, to);
    if (selection.whole || i !== last.row) text += cell.ending;
  }
  return text;
}
