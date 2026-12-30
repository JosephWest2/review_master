// One placement for everything that opens from a name: the hover card,
// definition choices and uses. The card sits beside the name's line, past
// the ink of the lines it overlaps, with an arrow at the name. Where there
// is no room beside, it opens above or below the name instead.
export interface Pane {
  left: number;
  right: number;
  top: number;
  bottom: number;
}
export interface Placement {
  // Minimum width beside the code, and the width above or below it.
  width: number;
  wide?: number;
  // A usage list can move up in the same column to show all its rows.
  fullHeight?: boolean;
  // A list can show fewer rows to fit; called with the height available.
  fit?: (room: number) => void;
  // A card can float over the toolbar in a short reader.
  float?: boolean;
  // A card above the name ends here, so that what is between them can be read.
  roof?: number;
}

// A list keeps its distance from the name while it follows it, instead
// of moving sideways as longer or shorter lines scroll past.
export interface Kept {
  arrow: string;
  left: number;
  dy: number;
  width: number;
  // The same choices keep their box; a longer list grows from the name.
  fixed?: number;
}

const gap = 16;
const margin = 6;
const clamp = (x: number, low: number, high: number) =>
  Math.max(low, Math.min(x, Math.max(low, high)));

// The code area of the name's side, inside the scroller's visible box.
export function paneOf(code: HTMLElement, side: string): Pane {
  const view = code.getBoundingClientRect();
  const cell = code.classList.contains("split")
    ? code.querySelector<HTMLElement>(`.row [data-side=${side}]`)
    : null;
  const own = cell?.getBoundingClientRect();
  // Within the window too, where the window is smaller than the layout.
  const { clientWidth, clientHeight } = document.documentElement;
  return {
    left: Math.max(view.left, own?.left ?? view.left) + 8,
    right:
      Math.min(
        view.left + code.clientWidth,
        own?.right ?? Infinity,
        clientWidth,
      ) - 8,
    top: Math.max(view.top, 0) + margin,
    bottom: Math.min(view.top + code.clientHeight, clientHeight) - margin,
  };
}

// Clip both the hover and the pinned list to the same horizontal viewport.
// Unwrapped lines move under the line numbers, in either pane.
export function visibleInk(
  host: HTMLElement,
  range: Range,
  ink = range.getBoundingClientRect(),
) {
  if (host.classList.contains("wrap")) return ink;
  const view = host.getBoundingClientRect();
  const line = range.startContainer.parentElement?.closest("code");
  const gutter = line?.previousElementSibling?.getBoundingClientRect();
  const left = Math.max(ink.left, view.left, gutter?.right ?? 0);
  const right = Math.min(
    ink.right,
    view.left + host.clientWidth,
    line?.matches(".source") ? line.getBoundingClientRect().right : innerWidth,
    innerWidth,
  );
  return new DOMRect(left, ink.top, Math.max(0, right - left), ink.height);
}

// The right edge of the source text on painted rows between two heights.
// Rows are measured once, on the first call.
export function inkEdge(code: HTMLElement, side: string) {
  const selector = code.classList.contains("split")
    ? `.row [data-side=${side}] .source`
    : ".row .source";
  let rows: [number, number, number][] | undefined;
  const measure = () => {
    const range = document.createRange();
    return Array.from(code.querySelectorAll(selector), (node) => {
      const row = node.getBoundingClientRect();
      range.selectNodeContents(node);
      return [row.top, row.bottom, range.getBoundingClientRect().right] as [
        number,
        number,
        number,
      ];
    });
  };
  return (top: number, bottom: number, from: number) => {
    rows ??= measure();
    let edge = from;
    for (const [low, high, right] of rows)
      if (high > top && low < bottom) edge = Math.max(edge, right);
    return edge;
  };
}

// Position a fixed card for a name. The name can be outside the pane while
// its text scrolls; the card then stays at the nearest edge, without arrow.
export function placeCard(
  card: HTMLElement,
  name: DOMRect,
  pane: Pane,
  edge: (top: number, bottom: number, from: number) => number,
  { width: least, wide = 560, fit, float, roof, fullHeight }: Placement,
  keep?: Kept,
): Kept | undefined {
  const style = card.style;
  style.left = style.top = style.bottom = style.width = style.maxWidth = "";
  // A card above the name holds its bottom edge, so rows that arrive
  // before the next placement grow it away from the name.
  const put = (top: number, up: boolean, height: number) => {
    if (up)
      style.bottom = `${document.documentElement.clientHeight - top - height}px`;
    else style.top = `${top}px`;
  };
  // The room a card can use, also once it is placed and shortened.
  const room = (px: number) => {
    style.maxHeight = `${Math.max(0, px)}px`;
    style.setProperty("--room", style.maxHeight);
  };
  room(pane.bottom - pane.top);
  const width = Math.min(least, innerWidth - 16);
  const y = (name.top + name.bottom) / 2;
  const shown = name.bottom > pane.top && name.top < pane.bottom;
  const arrow = (side: string, tip: number) => {
    // The corner inset can put a clamped tip beyond the visible ink.
    const beside = side === "left";
    const at = Number.parseFloat(beside ? style.top : style.left) + tip;
    const aimed = beside
      ? at >= name.top && at <= name.bottom
      : at >= name.left && at <= name.right;
    card.dataset.arrow = shown && name.width && aimed ? side : "";
    style.setProperty("--tip", `${tip}px`);
  };
  // A hover card pinned above or below the name keeps its box.
  if (keep && keep.arrow !== "left") {
    const up = keep.arrow === "down";
    style.width = `${keep.width}px`;
    style.left = `${keep.left}px`;
    room(
      keep.fixed ??
        (up ? name.top - 8 - pane.top : pane.bottom - name.bottom - 8),
    );
    const height = card.offsetHeight;
    let top = up ? name.top - 8 - height : name.bottom + 8;
    if (keep.fixed) top = name.top + keep.dy;
    put(
      shown ? top : clamp(top, pane.top, pane.bottom - height),
      up && !keep.fixed,
      height,
    );
    arrow(keep.arrow, clamp(y0x(name) - keep.left, 12, keep.width - 12));
    return keep;
  }
  // Beside: try the arrow near the top, the middle, then the bottom.
  if (pane.right - pane.left >= width + gap) {
    style.maxWidth = `${Math.max(width, pane.right - name.right - gap)}px`;
    if (fit) fit(pane.bottom - pane.top);
    const height = card.offsetHeight;
    // Prefer a place clear of all the text it overlaps. Failing that, stay
    // beside the name as long as the lines next to it leave room.
    const near = name.height * 2;
    if (
      keep?.arrow === "left" &&
      keep.left > name.right &&
      pane.right - keep.left >= width
    ) {
      style.maxWidth = `${pane.right - keep.left}px`;
      style.left = `${keep.left}px`;
      // A definition list can stay put while a few rows fit. Keep the
      // new offset when a list of uses moves up to make room.
      let h = card.offsetHeight;
      let top = Math.max(pane.top, name.top + keep.dy);
      if (!fullHeight && pane.bottom - top >= Math.min(h, 200)) {
        room(pane.bottom - top);
        h = Math.min(h, pane.bottom - top);
      } else top = clamp(top, pane.top, pane.bottom - h);
      style.top = `${top}px`;
      arrow("left", clamp(y - top, 12, h - 12));
      return fullHeight ? { ...keep, dy: top - name.top } : keep;
    }
    const tries: [number, number, number][] = [24, height / 2, height - 24].map(
      (offset) => {
        const top = clamp(y - offset, pane.top, pane.bottom - height);
        return [top, top - 8, top + height + 8];
      },
    );
    const top24 = clamp(y - 24, pane.top, pane.bottom - height);
    // Past every visible line first, so cards keep one edge as the pointer
    // moves between names.
    tries.unshift([top24, pane.top, pane.bottom]);
    tries.push([top24, name.top - near, name.bottom + near]);
    for (const [top, from, to] of tries) {
      const right = edge(from, to, name.right);
      const free = pane.right - right - gap;
      if (free < width) continue;
      style.maxWidth = `${free}px`;
      style.left = `${right + gap}px`;
      // The new width can change the height. Keep the arrow on the name.
      const h = card.offsetHeight;
      const w = card.offsetWidth;
      const y0 = clamp(Math.min(top, y - 12), pane.top, pane.bottom - h);
      style.top = `${y0}px`;
      arrow("left", clamp(y - y0, 12, h - 12));
      return { arrow: "left", left: right + gap, dy: y0 - name.top, width: w };
    }
  }
  // Above or below the name, using more of the pane's width.
  const w = Math.min(wide, pane.right - pane.left, innerWidth - 16);
  style.maxWidth = "";
  style.width = `${w}px`;
  const left = clamp(name.left - 32, pane.left, pane.right - w);
  style.left = `${left}px`;
  // The buttons of the window lie over everything.
  const bar = document.querySelector(".window-controls .top");
  const free = bar?.getBoundingClientRect().bottom ?? 0;
  const top0 = float && shown ? free + margin : pane.top;
  const bottom0 = float && shown ? innerHeight - margin : pane.bottom;
  const lid = Math.min(name.top, roof ?? name.top);
  const above = lid - 8 - top0;
  const below = bottom0 - name.bottom - 8;
  room(Math.max(above, below));
  if (fit) fit(Math.max(above, below));
  let height = card.offsetHeight;
  const up = height <= above || (height > below && above > below);
  const space = Math.max(0, up ? above : below);
  if (height > space) {
    room(space);
    height = card.offsetHeight;
  }
  const top = up ? lid - 8 - height : name.bottom + 8;
  put(clamp(top, top0, bottom0 - height), up, height);
  arrow(up ? "down" : "up", clamp(y0x(name) - left, 12, w - 12));
}

const y0x = (name: DOMRect) => (name.left + name.right) / 2;
