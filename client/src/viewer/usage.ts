import type { LocationList } from "../locations";
import type { Preview, Viewer } from "./target";

const gap = 16;
const inset = 8;
// Allow for both lines of controls before the uses response arrives.
const useHeight = 100;
const compactUseHeight = 76;
const pageHeight = 136;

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
export function placeNavigation(
  panel: HTMLElement,
  viewer: () => Viewer | undefined,
  source: LocationList["source"],
  preview?: Pick<Preview, "box" | "beside">,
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
  let arrowTarget: DOMRect | undefined;

  const tip = (ink?: DOMRect) => {
    arrowTarget = ink;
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

  const place = (pin?: Pick<Preview, "box" | "beside">) => {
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
    const definition = panel.classList.contains("definitionPanel");
    panel.classList.remove("above");
    panel.removeAttribute("style");
    // Keep passive signatures that overlap the toolbar out of the way
    // when there is space to open the list entirely inside the reader.
    const above = ink ? ink.top - area.top : 0;
    const below = ink ? area.bottom - ink.bottom : area.height;
    const short =
      area.height < 2 * useHeight || Math.max(above, below) < pageHeight;
    const box =
      ink && pin && (short || definition || pin.box.top >= area.top)
        ? pin.box
        : undefined;
    const minWidth = 320;
    const edge =
      !box && ink && target
        ? rightEdge(code, ink, right - minWidth - gap, target.side)
        : right;
    const room = right - edge - gap;
    const anchored = box ? !!pin?.beside : room >= minWidth;
    panel.classList.toggle("anchored", anchored);
    const compact = short && !anchored;
    panel.classList.toggle("shortList", compact);
    if (box) {
      panel.style.left = `${box.left - area.left}px`;
      panel.style.right = "auto";
      panel.style.width =
        definition || !anchored
          ? `${box.width}px`
          : `min(48rem, ${Math.max(right - box.left, box.width)}px)`;
    }
    if (ink && (box || compact)) {
      // A resolving signature or previous list can be shorter than the
      // controls and one complete choice. Measure the declaration with its
      // path. For uses, reserve two lines of controls while results load.
      let minimum = compact ? compactUseHeight : useHeight;
      let limit = Math.max(area.height * 0.56, pageHeight);
      const choices = panel.querySelector(".candidateRows");
      const first = choices?.firstElementChild;
      if (choices && first) {
        panel.style.maxHeight = "none";
        const controls =
          panel.getBoundingClientRect().height -
          choices.getBoundingClientRect().height;
        const row = first.getBoundingClientRect().height;
        minimum = controls + row;
        limit = box && box.height >= minimum ? box.height : controls + 5 * row;
      }
      let start = area.top;
      let end = area.bottom - inset;
      if (!anchored) {
        // In a short reader, borrow space over the toolbar and leave a
        // line plus its scrollbar free even when a jump adds a banner.
        const line = Math.ceil(parseFloat(getComputedStyle(code).lineHeight));
        const before = Math.min(
          ink.top - inset,
          area.bottom - line - 2 * inset,
        );
        const after = ink.bottom + inset;
        // Definition controls are below the choices. Use controls are at
        // the top and need to clear the desktop window's title bar.
        const ceiling = definition
          ? 0
          : (surface.closest("main")?.getBoundingClientRect().top ?? inset);
        const fitsAbove = before - ceiling >= minimum;
        if (
          fitsAbove &&
          (compact || (box && box.top < ink.top) || end - after < minimum)
        ) {
          start = ceiling;
          end = before;
          panel.classList.add("above");
        } else if (compact) {
          end = area.bottom - 4;
          start = end - minimum;
        } else start = after;
      }
      // With no preview, include the file heading above the first use.
      const preferred = box?.top ?? end - minimum - (definition ? 0 : 28);
      const y = Math.max(start, Math.min(preferred, end - minimum));
      panel.style.top = `calc(100% - ${area.bottom - y}px)`;
      panel.style.bottom = "auto";
      panel.style.maxHeight = `${Math.max(0, Math.min(end - y, limit))}px`;
      tip(anchored ? ink : undefined);
      return;
    }
    // Measure the space a full page can occupy while the first request
    // is in flight. Freezing the top of an empty list at the lower edge
    // would put the results below the window as soon as they arrive.
    if (!panel.querySelector(".results button")) panel.style.height = "100%";
    if (anchored && ink) {
      panel.style.left = `${edge + gap - area.left}px`;
      panel.style.width = `min(${definition ? 29 : 48}rem, ${room}px)`;
      panel.style.maxHeight = `min(33rem, ${Math.max(pageHeight, area.height * 0.56)}px)`;
      const y = (ink.top + ink.bottom) / 2;
      const top = Math.max(
        area.top + 2,
        Math.min(y - 25, area.bottom - panel.offsetHeight - inset),
      );
      panel.style.top = `calc(100% - ${area.bottom - top}px)`;
      tip(ink);
    } else {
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
    panel.style.height = "";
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
    } else if (arrowTarget) tip(arrowTarget);
  });
  const hideTip = (event: Event) => {
    if (event.target !== code || code.scrollTop !== arrowScroll) {
      arrowTarget = undefined;
      panel.classList.remove("pointing");
    }
  };
  place(preview);
  observer.observe(surface);
  // A reference request can fill the card after it has been pinned.
  observer.observe(panel);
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
