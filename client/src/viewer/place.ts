import type { Position } from "../navigation";
import type { Page, Rows } from "./rows";

// A place in an earlier version of the new file, as a place in this one. Lines
// can be added or removed above it. The old file is still the same, so an
// unchanged line on that screen is found again by its old number.
export async function followed(
  rows: Rows,
  page: Page,
  pos: Position,
): Promise<Position> {
  const { same, active, baseId, headId } = pos;
  if (!same || headId === page.after?.id || baseId !== page.before?.id)
    return pos;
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
  const top = await cell(same.old);
  if (!top) return pos;
  const shift = top.side === "head" ? top.line - same.line : 0;
  // A line that is only in the new file can be gone, with those before or
  // after it.
  const near = (line: number) =>
    Math.max(1, Math.min(page.head.lines, line + shift));
  const headLine = active?.headLine && near(active.headLine);
  // An old line that is still on screen keeps its number.
  const stays =
    pos.side === "base" && (await rows.locate("base", pos.line)) !== undefined;
  // The cursor stays on its side. An old line keeps its number there.
  const moves = active?.side === "head";
  const from = moves ? active.near : undefined;
  const at = from && (await cell(from.old));
  return {
    ...pos,
    ...(!stays && { ...top, offset: same.offset }),
    active: active && {
      ...active,
      headLine,
      ...(moves && {
        line:
          from && at?.side === "head"
            ? Math.min(page.head.lines, at.line + active.line - from.line)
            : near(active.line),
      }),
    },
  };
}
