import type { Side } from "../api";
import { ownRules } from "../look";
import { column, element, wheelPixels } from "./paint";

// The offset that shows a name that is cut off. Return to the start of the
// lines if it fits there, otherwise leave a third of the free room before it.
export function uncovered(
  x: number,
  ink: DOMRect,
  { left, right }: { left: number; right: number },
) {
  if (ink.left >= left && ink.right <= right) return x;
  const at = x + ink.left - left;
  const room = right - left - ink.width;
  return at <= room ? 0 : at - Math.max(0, room / 3);
}

// The lines of a pane move sideways together. The rows of a split
// comparison hold both sides, so no element can scroll one of them.
// Each pane has an offset, applied to its mounted lines, and a scroll bar.
export function sideways(
  host: HTMLElement,
  lines: Map<number, HTMLElement>,
  sides: Side[][],
  columns: Record<Side, number[]>,
  start: Partial<Record<Side, number>>,
  wrap: boolean,
  signal: AbortSignal,
) {
  const root = element("div", "panBars");
  host.parentElement?.append(root);
  const panes = sides.map((sides) => {
    const bar = element("div", "panBar");
    const thumb = element("div", "panThumb");
    bar.setAttribute("aria-controls", host.id);
    bar.ariaOrientation = "horizontal";
    bar.ariaLabel = `Scroll ${sides.length > 1 ? "the code" : sides[0]} sideways`;
    bar.append(thumb);
    root.append(bar);
    // Text the server can only estimate, such as Hebrew, widens the range
    // when it is mounted and measured.
    const x = start[sides[0]] ?? 0;
    // A pane that is wider or narrower for a while can clip the offset.
    // Remember the one the reader chose and return to it. At the right end
    // that is Infinity, which stays at the end when the range changes.
    return { sides, bar, thumb, x, given: x, chosen: x, grown: 0, limit: 0 };
  });
  type Pane = (typeof panes)[number];
  const pane = (side: Side) =>
    panes.find((p) => p.sides.includes(side)) ?? panes[0];
  const inks = (node: HTMLElement, { sides }: Pane) =>
    sides.flatMap((side) =>
      Array.from(
        node.querySelectorAll<HTMLElement>(`[data-side=${side}] .ink`),
      ),
    );
  // The line numbers and signs beside the code, once a row shows them.
  let gutter = 0;
  let letter = column(host);
  let unmeasured: [Pane, HTMLElement][] = [];
  let frame = 0;

  function shift(ink: HTMLElement, x: number) {
    ink.style.transform = x ? `translateX(${-Math.round(x)}px)` : "";
  }
  function draw({ bar, thumb, x, limit }: Pane) {
    const track = bar.clientWidth;
    const size = Math.max(24, (track * track) / (track + limit));
    thumb.hidden = !limit;
    bar.role = limit ? "scrollbar" : null;
    bar.ariaValueMin = "0";
    bar.ariaValueMax = String(limit);
    bar.ariaValueNow = String(Math.round(x));
    thumb.style.width = `${size}px`;
    thumb.style.left = `${limit && ((track - size) * x) / limit}px`;
  }
  // Whether the pane had room to move.
  function move(pane: Pane, to: number, chosen = true) {
    const x = Math.max(0, Math.min(to, pane.limit));
    if (chosen) pane.chosen = x && x === pane.limit ? Infinity : x;
    if (x === pane.x) return false;
    pane.x = x;
    for (const node of lines.values())
      for (const ink of inks(node, pane)) shift(ink, x);
    draw(pane);
    // An open list moves in the same frame as the code.
    host.dispatchEvent(new Event("rvw-across"));
    // Like a native scroll, once before the next paint.
    frame ||= requestAnimationFrame(() => {
      frame = 0;
      host.dispatchEvent(new Event("scroll"));
    });
    return true;
  }
  // Measure what the server could not know. Whether that needs more room.
  function measure() {
    let more = false;
    for (const [pane, ink] of unmeasured) {
      const width = ink.offsetWidth;
      if (width > pane.grown) more = true;
      pane.grown = Math.max(pane.grown, width);
    }
    unmeasured = [];
    return more;
  }
  function fit() {
    const source = host.querySelector<HTMLElement>(".source");
    const ink = source?.firstElementChild;
    if (wrap || !source?.parentElement || !(ink instanceof HTMLElement)) return;
    gutter = source.parentElement.clientWidth - source.clientWidth;
    measure();
    const padding = 2 * (ink.offsetLeft - source.offsetLeft);
    letter = column(host);
    const tab = Number.parseInt(getComputedStyle(host).tabSize, 10) - 1;
    for (const pane of panes) {
      const text = Math.max(
        pane.grown,
        letter.width *
          Math.max(...pane.sides.map((side) => columns[side][tab] ?? 0)),
      );
      pane.limit = Math.max(
        0,
        Math.ceil(text + padding - pane.bar.clientWidth + gutter),
      );
    }
    root.classList.toggle(
      "overflowing",
      panes.some((p) => p.limit),
    );
    for (const pane of panes) {
      move(pane, pane.chosen, false);
      draw(pane);
    }
  }
  function add(node: HTMLElement) {
    if (wrap) return;
    for (const pane of panes)
      for (const ink of inks(node, pane)) {
        if (pane.x) shift(ink, pane.x);
        if (
          ownRules() ||
          !letter.fixed ||
          /[^\t -~]/.test(ink.textContent ?? "")
        )
          unmeasured.push([pane, ink]);
      }
  }
  // The visible part of a pane's code, without its gutter.
  function view({ bar }: Pane) {
    const { left, right } = bar.getBoundingClientRect();
    return { left: left + gutter, right };
  }
  function wheel(e: WheelEvent, target?: Pane) {
    // A list at a name is inside the code, and moves by itself.
    if (e.target instanceof Element && e.target.closest(".popover")) return;
    const across = e.shiftKey || !!target;
    const delta = across ? e.deltaX || e.deltaY : e.deltaX;
    if (e.ctrlKey || (!across && Math.abs(e.deltaY) >= Math.abs(delta))) return;
    const pane =
      target ??
      panes.find((p) => e.clientX < p.bar.getBoundingClientRect().right) ??
      panes[panes.length - 1];
    if (!pane.limit) return;
    if (e.cancelable) e.preventDefault();
    move(pane, pane.x + delta * wheelPixels(e, host));
  }
  if (!wrap) {
    host.addEventListener("wheel", wheel, { signal, passive: false });
    for (const pane of panes) {
      const { bar, thumb } = pane;
      let grab: number | undefined;
      const drag = (e: PointerEvent) => {
        if (grab === undefined) return;
        const x = e.clientX - bar.getBoundingClientRect().left - grab;
        const room = bar.clientWidth - thumb.offsetWidth;
        if (room > 0) move(pane, (pane.limit * x) / room);
      };
      bar.onpointerdown = (e) => {
        if (e.button || !pane.limit) return;
        const { left, right, width } = thumb.getBoundingClientRect();
        // A press beside the thumb brings its middle there.
        const held = e.clientX >= left && e.clientX <= right;
        grab = held ? e.clientX - left : width / 2;
        bar.setPointerCapture(e.pointerId);
        e.preventDefault();
        drag(e);
      };
      bar.onpointermove = drag;
      bar.onlostpointercapture = () => {
        grab = undefined;
      };
      bar.addEventListener("wheel", (e) => wheel(e, pane), { passive: false });
    }
  }
  const observer = new ResizeObserver(fit);
  for (const { bar } of panes) observer.observe(bar);
  signal.addEventListener("abort", () => {
    observer.disconnect();
    cancelAnimationFrame(frame);
    root.remove();
  });
  return {
    add,
    // Once the first rows are mounted, and when one needs more room.
    settle() {
      if (measure() || !gutter) fit();
    },
    // A new font or size changes every width.
    reset() {
      gutter = 0;
      letter = column(host);
      unmeasured = [];
      for (const pane of panes) pane.grown = 0;
      for (const node of lines.values()) add(node);
      fit();
    },
    left: (side: Side) => pane(side).x,
    // For the next layout. A pane of both sides that was not moved keeps the
    // offset that each of them came with.
    offsets() {
      const of = (side: Side) => {
        const { chosen, given, x } = pane(side);
        return chosen === given ? (start[side] ?? 0) : x;
      };
      return { head: of("head"), base: of("base") };
    },
    by(side: Side, delta: number) {
      const p = pane(side);
      return move(p, p.x + delta);
    },
    // How far a point is outside the code of a pane.
    beyond(side: Side, x: number) {
      const { left, right } = view(pane(side));
      return x - Math.max(left, Math.min(x, right));
    },
    reveal(side: Side, ink: DOMRect) {
      const p = pane(side);
      move(p, uncovered(p.x, ink, view(p)));
    },
  };
}
