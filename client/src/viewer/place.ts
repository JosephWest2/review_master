import type { Position } from "../navigation";
import { type Page, Rows } from "./rows";

// The new line at `line`, in the middle of the ten lines on each side of it. The
// history keeps them, so long lines are cut.
const each = 10;
export const textAround = (rows: Rows, line: number) =>
  Array.from({ length: 2 * each + 1 }, (_, i) =>
    rows.at("head", line - each + i)?.head?.text.slice(0, 100),
  );

// Where the line with this text around it is now, at most a page from where it
// is expected. Edits come on either side of a line, so no other line tells how
// far it went. A text that is there once says where it is, and one that is there
// often, such as a brace, says little. Without an answer the line is where it is
// expected.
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
  const first = expected - reach - each;
  const texts = Array.from({ length: 2 * (reach + each) + 1 }, (_, i) =>
    rows.at("head", first + i)?.head?.text.slice(0, 100),
  );
  const times = new Map<string | undefined, number>();
  for (const text of texts) times.set(text, (times.get(text) ?? 0) + 1);
  let best = { line: expected, sure: 0 };
  for (let i = 0; i <= 2 * reach; i++) {
    // From the expected line outwards, so that the nearest of equals counts.
    const away = i % 2 ? (i + 1) / 2 : -i / 2;
    const start = reach + away;
    let sure = 0;
    around.forEach((text, k) => {
      if (text !== undefined && text === texts[start + k])
        sure += 1 / (times.get(text) ?? 1);
    });
    // The line itself counts more than all around it.
    if (sure >= 1 && texts[start + each] === around[each]) sure += each * 3;
    if (sure >= 1 && sure > best.sure) best = { line: expected + away, sure };
  }
  return best.line;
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
  if (!same && !active?.around) return pos;
  if (headId === page.after?.id || baseId !== page.before?.id) return pos;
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
  const top = same && (await cell(same.old));
  const shift = same && top?.side === "head" ? top.line - same.line : 0;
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
    moved = { ...active, line };
  }
  if (!top) return { ...pos, active: moved };
  // An old line that is still on screen keeps its number.
  const stays =
    pos.side === "base" && (await rows.locate("base", pos.line)) !== undefined;
  return {
    ...pos,
    ...(!stays && { ...top, offset: same.offset }),
    active: moved && {
      ...moved,
      headLine: moved.headLine && near(moved.headLine),
    },
  };
}
