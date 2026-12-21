import { inkEdge, type Kept, type Pane, paneOf, placeCard } from "./popover";
import type { Source, Viewer } from "./target";

// A list has two states, chosen afresh at every placement:
// - At its name, while the name is in the pane: beside, above or below it,
//   with an arrow. Above or below, it opens on the side with room and keeps
//   that side while its first result fits there.
// - Docked, while the name is out of the pane or no place at the name
//   leaves the reader's destination clear: the pane's bottom right, or its
//   top right if that covers the destination, without an arrow.
// Either way it stays inside its code pane. The destination is the place
// the last cursor move, Find match or opened result went to.
export function placeNavigation(
  panel: HTMLElement,
  viewer: () => Viewer | undefined,
  source: Source | undefined,
  // The box of a hover card that becomes this list.
  pinned?: DOMRect,
) {
  const surface = panel.parentElement;
  const canvas = surface?.querySelector<HTMLElement>(".canvas");
  const code = canvas?.querySelector<HTMLElement>(".code");
  if (!surface || !canvas || !code) return;
  let closed = false;
  let frame = 0;
  const definition = panel.classList.contains("definitionPanel");
  // A card beside its name, or showing these choices, becomes the list in
  // place. A card above or below only showed what fit there.
  const opening = pinned && source && viewer()?.nameRect(source);
  const arrow = panel.dataset.arrow;
  let kept: Kept | undefined =
    pinned &&
    opening &&
    arrow &&
    (arrow === "left" || definition) &&
    (pinned.right <= opening.left ||
      pinned.left >= opening.right ||
      pinned.bottom <= opening.top ||
      pinned.top >= opening.bottom)
      ? {
          arrow,
          left: pinned.left,
          dy: pinned.top - opening.top,
          width: pinned.width,
          fixed: definition ? pinned.height : undefined,
        }
      : undefined;
  // The destination in the code's scrolled coordinates.
  let destination: DOMRect | undefined;
  let docked = "";

  const overlaps = (a: DOMRect, b: DOMRect) =>
    a.right > b.left &&
    a.left < b.right &&
    a.bottom > b.top &&
    a.top < b.bottom;
  const outside = (pane: Pane) => {
    const box = panel.getBoundingClientRect();
    return (
      box.left < pane.left - 1 ||
      box.right > pane.right + 1 ||
      box.top < pane.top - 1 ||
      box.bottom > pane.bottom + 1
    );
  };
  // A list that can't show a whole result doesn't fit where it is.
  const clipped = () => {
    const list = panel.querySelector<HTMLElement>(".results");
    const row = list?.querySelector("button");
    return !!list && !!row && list.clientHeight + 1 < row.offsetHeight;
  };
  // The destination now, if it is in the pane.
  const spot = (pane: Pane) => {
    const ink =
      destination &&
      new DOMRect(
        destination.x,
        destination.y - code.scrollTop,
        destination.width,
        destination.height,
      );
    return ink && ink.bottom > pane.top && ink.top < pane.bottom
      ? ink
      : undefined;
  };
  const hidden = (pane: Pane) => {
    const ink = spot(pane);
    return !!ink && overlaps(panel.getBoundingClientRect(), ink);
  };
  const atName = (name: DOMRect, pane: Pane) => {
    const width = definition ? 260 : 320;
    const wide = definition ? 464 : 768;
    const at = (keep?: Kept) =>
      placeCard(
        panel,
        name,
        pane,
        inkEdge(code, source?.side ?? "head"),
        {
          width,
          wide,
        },
        keep,
      );
    // Above and below, as a fresh placement there would be.
    const across = (to: string): Kept => {
      const w = Math.min(wide, pane.right - pane.left, innerWidth - 16);
      const left = Math.max(
        pane.left,
        Math.min(name.left - 32, pane.right - w),
      );
      return { arrow: to, left, dy: 0, width: w };
    };
    const tries = [undefined, across("up"), across("down")];
    for (const keep of kept ? [kept, ...tries] : tries) {
      const result = at(keep);
      if (!panel.dataset.arrow || outside(pane) || clipped() || hidden(pane))
        continue;
      const to = panel.dataset.arrow;
      kept =
        to === "left" || keep?.fixed
          ? (result ?? keep)
          : { ...across(to), left: Number.parseFloat(panel.style.left) };
      return true;
    }
    kept = undefined;
    return false;
  };
  // Docked at the pane's bottom or top right, clear of the destination
  // and the name where either place is. Otherwise the list takes the
  // largest band of the pane between them.
  const dock = (pane: Pane, name?: DOMRect) => {
    const style = panel.style;
    const across = pane.right - pane.left;
    const w = Math.min(
      across,
      definition ? 464 : Math.max(528, Math.min(768, across * 0.48)),
    );
    const tall = pane.bottom - pane.top;
    const h = Math.min(tall, Math.max(208, tall * 0.46), 512);
    panel.dataset.arrow = "";
    Object.assign(style, { left: `${pane.right - w}px`, width: `${w}px` });
    Object.assign(style, { maxWidth: "", bottom: "" });
    const fill = (top: number, height: number) => {
      style.maxHeight = `${height}px`;
      style.setProperty("--room", style.maxHeight);
      style.top = `${top}px`;
    };
    const avoid = [spot(pane), name].filter((r): r is DOMRect => !!r);
    const free = () => {
      const box = panel.getBoundingClientRect();
      return !avoid.some((r) => overlaps(box, r));
    };
    const put = (place: string) => {
      docked = place;
      fill(pane.top, h);
      if (place === "bottom")
        style.top = `${pane.bottom - Math.min(h, panel.offsetHeight)}px`;
    };
    put(docked === "top" ? "top" : "bottom");
    if (free()) return;
    put(docked === "top" ? "bottom" : "top");
    if (free()) return;
    let band = [pane.top, pane.top];
    let from = pane.top;
    for (const r of [...avoid, new DOMRect(0, pane.bottom + 4, 0, 0)].sort(
      (a, b) => a.top - b.top,
    )) {
      const to = Math.min(r.top - 4, pane.bottom);
      if (to - from > band[1] - band[0]) band = [from, to];
      from = Math.max(from, r.bottom + 4);
    }
    fill(band[0], Math.min(h, band[1] - band[0]));
  };

  const place = () => {
    frame = 0;
    if (closed || !panel.isConnected || !source) return;
    panel.classList.add("popover");
    const pane = paneOf(code, source.side);
    // A short reader leaves no room to read results under a declaration.
    panel.classList.toggle("short", pane.bottom - pane.top < 360);
    const name = viewer()?.nameRect(source);
    const layout = () => {
      const shown = name && name.bottom > pane.top && name.top < pane.bottom;
      if (shown && atName(name, pane)) docked = "";
      else dock(pane, shown ? name : undefined);
    };
    layout();
    // A pane too short to show a result anywhere lends the list the space
    // above it, as before lists followed their names.
    if (clipped() && pane.top > 6) {
      pane.top = 6;
      layout();
    }
    // The chosen result stays in view as the list's box changes.
    const row = panel.querySelector(".results .chosen");
    for (const scroller of [panel.querySelector(".results"), panel]) {
      const view = scroller?.getBoundingClientRect();
      const box = row?.getBoundingClientRect();
      if (!scroller || !view || !box) break;
      if (box.bottom > view.bottom)
        scroller.scrollTop += box.bottom - view.bottom;
      if (box.top < view.top) scroller.scrollTop -= view.top - box.top;
    }
  };
  const schedule = () => {
    if (!frame) frame = requestAnimationFrame(place);
  };

  // Scroll the source so the destination isn't under a docked list,
  // making room at a file boundary when the code can't scroll farther.
  // In an unwrapped comparison each side scrolls horizontally on its own.
  // Bring the destination into view there.
  const inView = () => {
    const v = viewer();
    const target = v?.target();
    let ink = v?.destinationRect();
    if (!v || !target) return;
    if (ink && !code.classList.contains("wrap")) {
      const scroller = code.classList.contains("split")
        ? code.querySelector<HTMLElement>(
            `.row.active [data-side=${target.side}] .source`,
          )
        : code;
      const view = scroller?.getBoundingClientRect();
      if (
        scroller &&
        view &&
        (ink.left < view.left || ink.right > view.right)
      ) {
        scroller.scrollLeft +=
          ink.left - view.left - Math.max(0, (view.width - ink.width) / 3);
        ink = v.destinationRect();
      }
    }
    return ink;
  };
  const reveal = () => {
    const v = viewer();
    const ink = inView();
    if (!v) return;
    const box = panel.getBoundingClientRect();
    if (
      !ink ||
      ink.right <= box.left ||
      ink.left >= box.right ||
      ink.bottom <= box.top ||
      ink.top >= box.bottom
    )
      return;
    const area = surface.getBoundingClientRect();
    const before = box.top - area.top >= area.bottom - box.bottom;
    const top = before ? area.top : box.bottom + 4;
    const bottom = before ? box.top - 4 : area.bottom;
    if (
      before &&
      code.scrollHeight - code.scrollTop - code.clientHeight <
        ink.bottom - bottom
    )
      canvas.style.marginBottom = `${area.bottom - bottom}px`;
    if (!before && code.scrollTop < top - ink.top)
      canvas.style.marginTop = `${top - area.top}px`;
    v.revealBetween(top, bottom);
  };
  // A cursor move, Find match or opened result is a new destination. The
  // list moves off it. If it can't, the code scrolls it clear.
  const moved = () => {
    queueMicrotask(() => {
      if (closed) return;
      const ink = inView();
      destination =
        ink &&
        new DOMRect(ink.x, ink.y + code.scrollTop, ink.width, ink.height);
      cancelAnimationFrame(frame);
      place();
      if (
        destination &&
        !panel.dataset.arrow &&
        hidden(paneOf(code, source?.side ?? "head"))
      )
        reveal();
    });
  };
  place();
  // A new size places the list afresh.
  let size = "";
  const observer = new ResizeObserver(() => {
    const now = `${surface.clientWidth} ${surface.clientHeight}`;
    if (size && now !== size) kept = undefined;
    size = now;
    schedule();
  });
  observer.observe(surface);
  // Results and a pending lookup can change the panel's height.
  observer.observe(panel);
  // Rows arriving can need another place. Place before they are painted.
  const rows = new MutationObserver(() => {
    cancelAnimationFrame(frame);
    place();
  });
  rows.observe(panel, { childList: true, subtree: true });
  code.addEventListener("scroll", schedule, true);
  return {
    moved,
    destroy() {
      closed = true;
      cancelAnimationFrame(frame);
      observer.disconnect();
      rows.disconnect();
      code.removeEventListener("scroll", schedule, true);
      canvas.style.marginTop = "";
      canvas.style.marginBottom = "";
    },
  };
}
