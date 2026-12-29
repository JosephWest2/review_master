import type { Side } from "../api";
import type { Position } from "../navigation";
import { type Page, type Row, Rows } from "./rows";

// The new line at `line`, in the middle of the ten lines on each side of it. The
// history keeps them, so long lines are cut. Indentation can change around a line.
const each = 10;
const textOf = (rows: Rows, line: number) =>
  rows.at("head", line)?.head?.text.trim().slice(0, 100);
export const textAround = (rows: Rows, line: number) =>
  Array.from({ length: 2 * each + 1 }, (_, i) => textOf(rows, line - each + i));

// Two equal lines, `i` of those around the cursor and `j` of the new ones, and
// the pair before them.
interface Pair {
  i: number;
  j: number;
  score: number;
  before?: Pair;
}

// Where the middle of `around` is in `texts`, which has it at `expected` if it
// did not move. The two are lined up in order, as a diff does, and stay as close
// together as they can: a pair of equal lines counts one, a change of the distance
// between the two texts costs one, and each new line passed over a hundredth. A
// line without a word, such as a brace, is everywhere and counts a half, unless it
// is the line itself.
function linedUp(
  around: (string | undefined)[],
  texts: (string | undefined)[],
  expected: number,
) {
  const start = expected - each;
  const passed = 1 / 100;
  // The last pair at each distance, and the best one at each new line.
  const straight = new Map<number, Pair>();
  const ends: (Pair | undefined)[] = [];
  let best: Pair | undefined;
  around.forEach((text, i) => {
    if (text === undefined) return;
    const pairs: Pair[] = [];
    // The best pair above the new line, and what is left of its score there.
    let lead: Pair | undefined;
    let left = 0;
    texts.forEach((now, j) => {
      if (now === text) {
        const moved = Math.abs(j - i - start);
        const pair: Pair = { i, j, score: moved && -1 - moved * passed };
        const go = (before: Pair | undefined, score: number) => {
          if (before && score > pair.score)
            Object.assign(pair, { before, score });
        };
        const last = straight.get(j - i);
        if (last) go(last, last.score - (j - last.j - 1) * passed);
        go(lead, left - 1);
        pair.score += i === each || /[\p{L}\p{N}]/u.test(text) ? 1 : 0.5;
        pairs.push(pair);
        if (!best || pair.score > best.score) best = pair;
      }
      left -= passed;
      const end = ends[j];
      if (end && (!lead || end.score > left)) {
        lead = end;
        left = end.score;
      }
    });
    for (const pair of pairs) {
      straight.set(pair.j - i, pair);
      if (pair.score > (ends[pair.j]?.score ?? -Infinity)) ends[pair.j] = pair;
    }
  });
  // A few lines can be equal anywhere.
  if (!best || best.score < 2.5) return expected;
  let above: Pair | undefined = best;
  let below = best;
  while (above && above.i > each) {
    below = above;
    above = above.before;
  }
  // The line itself changed or is gone. It is as far from the pair above it as it
  // was, but not past the pair below it.
  if (!above) return below.j + each - below.i;
  const at = above.j + each - above.i;
  if (above.i === each || below === above) return at;
  return Math.max(above.j + 1, Math.min(below.j - 1, at));
}

// Where the line with this text around it is now, at most a page from where it
// is expected. Edits come on either side of a line, so no single line tells how
// far it went. Without an answer it is where it is expected.
async function foundAgain(
  rows: Rows,
  around: (string | undefined)[],
  expected: number,
) {
  const row = await rows.locate("head", expected);
  if (row === undefined) return expected;
  await rows.ensure(row - each, row + each + 1);
  const there = textAround(rows, expected);
  if (around.every((text, i) => text === there[i])) return expected;
  const reach = Rows.pageSize;
  await rows.ensure(row - reach, row + reach);
  const first = expected - reach;
  const texts = Array.from({ length: 2 * reach + 1 }, (_, i) =>
    textOf(rows, first + i),
  );
  return first + linedUp(around, texts, reach);
}

// A place in an earlier version of the new file, as a place in this one. Lines
// can be added or removed above it. The old file is still the same, so an
// unchanged line on that screen is found again by its old number.
export async function followed(
  rows: Rows,
  page: Page,
  pos: Position,
): Promise<Position> {
  const { same, active, baseId, headId } = pos;
  if (!same && !active?.around && !pos.around) return pos;
  if (headId === page.after?.id) return pos;
  // Nothing here is found by its old number in the new side alone.
  if (baseId !== page.before?.id && rows.input.layout !== "head") return pos;
  // Without new lines there is nothing to carry over.
  if (!page.head.lines) return pos;
  const cell = async (line: number) => {
    const [found] = await rows.find([{ side: "base", line }]);
    if (!found) return;
    await rows.ensure(found.row, found.row + 1);
    const row = rows.data.get(found.row);
    if (row?.head) return { side: "head" as const, line: row.head.line };
    if (row?.base) return { side: "base" as const, line: row.base.line };
  };
  let top = same && (await cell(same.old));
  if (!same && pos.around) {
    const expected = Math.min(page.head.lines, pos.line);
    const line = await foundAgain(rows, pos.around, expected).catch(
      () => expected,
    );
    const last = page.head.lines;
    top = { side: "head", line: Math.max(1, Math.min(last, line)) };
  }
  const was = same ?? pos;
  const shift = top?.side === "head" ? top.line - was.line : 0;
  // A line that is only in the new file can be gone, with those before or
  // after it.
  const near = (line: number) =>
    Math.max(1, Math.min(page.head.lines, line + shift));
  // The cursor stays on its side. An old line keeps its number there.
  let moved = active;
  if (active?.side === "head") {
    const at = active.old ? await cell(active.old) : undefined;
    let line = near(active.line);
    if (at?.side === "head") line = at.line;
    else if (active.around)
      line = await foundAgain(rows, active.around, line).catch(() => line);
    line = Math.max(1, Math.min(page.head.lines, line));
    moved = { ...active, line };
  }
  if (!top) return { ...pos, active: moved };
  // An old line that is still on screen keeps its number.
  const stays =
    pos.side === "base" && (await rows.locate("base", pos.line)) !== undefined;
  return {
    ...pos,
    ...(!stays && { ...top, offset: was.offset }),
    active: moved && {
      ...moved,
      headLine: moved.headLine && near(moved.headLine),
    },
  };
}

// The place in Changes only when it leaves out the line that the reader was at.
// The cursor goes to the nearest line that shows. That line, or without a cursor
// the first one of the screen that still shows, stays where it was.
export async function stillShown(
  rows: Rows,
  page: Page,
  pos: Position,
): Promise<Position> {
  const at = pos.active ?? pos;
  // A jump has no offset, and shows its own line.
  if (!rows.input.changes_only || at.offset === undefined) return pos;
  const [found] = await rows.find([at]);
  if (found?.old !== "unchanged") return pos;
  const sameFile =
    pos.headId === page.after?.id && pos.baseId === page.before?.id;
  const seen = (sameFile && pos.seen) || [];
  if (!pos.active) {
    const lines = seen.map(([head, base = 0, offset]) =>
      head
        ? { side: "head" as const, line: head, offset }
        : { side: "base" as const, line: base, offset },
    );
    const shown = await rows.find(lines);
    const first = lines.find((_, i) => shown[i] && !shown[i].old);
    if (first) return { ...pos, ...first };
  }
  const near = await nearest(rows, found.row, at);
  if (!near) return pos;
  if (!pos.active) return { ...pos, ...near, offset: 0 };
  const was = seen.find(
    ([head, base]) => (near.side === "head" ? head : base) === near.line,
  );
  const active = { ...near, column: 1, offset: was?.[2] ?? at.offset };
  return { ...pos, ...near, offset: pos.offset, active };
}

// The line that shows nearest to one left out at this row, on its side if there
// is one.
async function nearest(
  rows: Rows,
  row: number,
  { side, line }: { side: Side; line: number },
) {
  const reach = Rows.pageSize / 2;
  await rows.ensure(row - reach, row + reach);
  for (const of of [side, side === "head" ? "base" : "head"] as const) {
    const [above, below] = [-1, 1].map((step) => {
      let i = row + step;
      while (rows.data.has(i) && !rows.data.get(i)?.[of]) i += step;
      const cell = rows.data.get(i)?.[of];
      // The numbers of the other side say nothing about the distance.
      const far = cell && Math.abs(of === side ? cell.line - line : i - row);
      return cell && { side: of, line: cell.line, far: far ?? 0 };
    });
    const best = above && below && below.far < above.far ? below : above;
    const found = best ?? below;
    if (found) return { side: found.side, line: found.line };
  }
}

// What a person reads of a row. The old file is the same, so its lines keep their
// numbers.
const reads = (row?: Row) =>
  row &&
  JSON.stringify([
    row.head?.text,
    row.base?.text,
    row.base?.line,
    row.changed,
    row.left_out,
    row.removed_before,
    row.removed_after,
  ]);

// Whether the rows from `first` to `last` are the same in another version of the
// file, where they are `by` rows further down.
export function sameRows(
  rows: Pick<Rows, "data">,
  next: Pick<Rows, "data">,
  first: number,
  last: number,
  by: number,
) {
  for (let i = first; i <= last; i++) {
    const row = reads(rows.data.get(i));
    if (!row || row !== reads(next.data.get(i + by))) return false;
  }
  return true;
}
