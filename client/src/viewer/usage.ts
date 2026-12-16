import type { LocationList } from "../locations";
import type { Viewer } from "./target";

const gap = 16;
const inset = 8;

// Anchor beside the source ink, not the cell (which fills its pane).
// Prefer the whole visible block, then the line the reader pointed at.
function rightEdge(
  code: HTMLElement,
  name: DOMRect,
  limit: number,
  activeSide: string,
) {
  const range = document.createRange();
  const view = code.getBoundingClientRect();
  const side = code.classList.contains("split")
    ? `[data-side=${activeSide}] `
    : "";
  let all = name.right;
  let line = name.right;
  for (const node of code.querySelectorAll(`.row ${side}.source`)) {
    const row = node.getBoundingClientRect();
    if (row.bottom < view.top || row.top > view.bottom) continue;
    const here = row.bottom > name.top && row.top < name.bottom;
    if (!here && all > limit) continue;
    range.selectNodeContents(node);
    const end = range.getBoundingClientRect().right;
    all = Math.max(all, end);
    if (here) line = Math.max(line, end);
  }
  return all <= limit ? all : line;
}

// A list owns its opening position. Paging and following a result can
// change both the file and its banner without moving the controls.
export function placeUses(
  panel: HTMLElement,
  viewer: () => Viewer | undefined,
  source: LocationList["source"],
) {
  const surface = panel.parentElement;
  const canvas = surface?.querySelector<HTMLElement>(".canvas");
  const code = canvas?.querySelector<HTMLElement>(".code");
  if (!surface || !canvas || !code) return;
  let width = 0;
  let height = 0;
  let jumped = false;
  let closed = false;
  let arrowScroll = 0;

  const tip = (ink?: DOMRect) => {
    arrowScroll = code.scrollTop;
    const box = panel.getBoundingClientRect();
    const y = ink ? (ink.top + ink.bottom) / 2 - box.top : -1;
    const points = ink && ink.right <= box.left && y >= 0 && y <= box.height;
    panel.classList.toggle("pointing", !!points);
    if (points)
      panel.style.setProperty(
        "--tip",
        `${Math.min(box.height - 10, Math.max(10, y))}px`,
      );
  };

  const place = () => {
    if (!panel.isConnected) return;
    const area = surface.getBoundingClientRect();
    width = area.width;
    height = innerHeight;
    const v = viewer();
    const target = v?.target();
    const origin =
      !jumped &&
      target &&
      source &&
      source.side === target.side &&
      source.path === target.path &&
      source.line === target.cell.line;
    const ink =
      target && v?.destinationRect(origin ? source.columns : undefined);
    const right =
      (code.clientWidth ? code.getBoundingClientRect().right : area.right) -
      inset;
    const minWidth = 320;
    const edge =
      ink && target
        ? rightEdge(code, ink, right - minWidth - gap, target.side)
        : right;
    const room = right - edge - gap;
    const anchored = room >= minWidth;
    panel.classList.toggle("anchored", anchored);
    panel.classList.remove("above");
    panel.removeAttribute("style");
    if (anchored && ink) {
      panel.style.left = `${edge + gap - area.left}px`;
      panel.style.width = `min(48rem, ${room}px)`;
      panel.style.maxHeight = `min(33rem, ${area.height * 0.56}px)`;
      const y = (ink.top + ink.bottom) / 2;
      const top = Math.max(
        area.top + 2,
        Math.min(y - 25, area.bottom - panel.offsetHeight - inset),
      );
      panel.style.top = `calc(100% - ${area.bottom - top}px)`;
      tip(ink);
    } else {
      const above = ink ? ink.top - area.top : 0;
      const below = ink ? area.bottom - ink.bottom : area.height;
      panel.classList.toggle("above", above > below);
      panel.style.setProperty("--height", `${area.height * 0.46}px`);
      panel.style.setProperty("--room", `${Math.max(above, below)}px`);
      // Anchor both layouts to the stable bottom edge. The first jump
      // can insert a banner above the code or change the reading note.
      const fromBottom = area.bottom - panel.getBoundingClientRect().top;
      panel.style.top = `calc(100% - ${fromBottom}px)`;
      panel.style.bottom = "auto";
      tip();
    }
  };

  const reveal = () => {
    const v = viewer();
    const target = v?.target();
    if (!v || !target) return;
    let ink = v.destinationRect();
    // In an unwrapped comparison each side scrolls horizontally on its
    // own. Reveal the name there before checking for panel overlap.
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
    const box = panel.getBoundingClientRect();
    if (
      ink &&
      ink.right > box.left &&
      ink.left < box.right &&
      ink.bottom > box.top &&
      ink.top < box.bottom
    ) {
      // Keep the panel still. Scroll the source, making room at a file
      // boundary when its first or last row couldn't scroll any farther.
      const area = surface.getBoundingClientRect();
      const above = box.top - area.top;
      const below = area.bottom - box.bottom;
      const before = above >= below;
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
    }
    tip(v.destinationRect());
  };
  const clearRoom = () => {
    canvas.style.marginTop = "";
    canvas.style.marginBottom = "";
  };
  function jump() {
    jumped = true;
    queueMicrotask(() => {
      if (!closed) reveal();
    });
  }
  const observer = new ResizeObserver(() => {
    if (
      width !== surface.getBoundingClientRect().width ||
      height !== innerHeight
    ) {
      clearRoom();
      place();
      if (jumped) reveal();
    }
  });
  const hideTip = (event: Event) => {
    if (event.target !== code || code.scrollTop !== arrowScroll)
      panel.classList.remove("pointing");
  };
  place();
  observer.observe(surface);
  code.addEventListener("scroll", hideTip, true);
  return {
    jump,
    destroy() {
      closed = true;
      observer.disconnect();
      code.removeEventListener("scroll", hideTip, true);
      clearRoom();
    },
  };
}
