import { inkEdge, type Kept, paneOf, placeCard } from "./popover";
import type { Source, Viewer } from "./target";

// A list stays beside the name that opened it, where its hover card was,
// and follows that name as the code scrolls. Opening a result leaves the
// list where it is, so stepping and paging never move its controls.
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
  let jumped = false;
  let closed = false;
  let frame = 0;
  const definition = panel.classList.contains("definitionPanel");
  // A hover card pinned as this list stays where it was.
  const opening = pinned && source && viewer()?.nameRect(source);
  // A card floating over the toolbar moves into the reader, unless the
  // reader is too short to hold the list anyway.
  const pane = source && paneOf(code, source.side);
  const inside =
    pinned &&
    pane &&
    (pane.bottom - pane.top < 320 ||
      (pinned.top >= pane.top - 6 && pinned.bottom <= pane.bottom + 6));
  const arrow = panel.dataset.arrow;
  // A card shown for another name, such as one under the pointer while a
  // selection names the list, has no place to keep if it covers this name.
  const clear =
    opening &&
    pinned &&
    (pinned.right <= opening.left ||
      pinned.left >= opening.right ||
      pinned.bottom <= opening.top ||
      pinned.top >= opening.bottom);
  let kept: Kept | undefined =
    pinned && inside && opening && arrow && clear
      ? {
          arrow,
          left: pinned.left,
          dy: pinned.top - opening.top,
          width: pinned.width,
          outside:
            !!pane && (pinned.top < pane.top || pinned.bottom > pane.bottom),
          fixed: definition ? pinned.height : undefined,
        }
      : undefined;

  const place = () => {
    frame = 0;
    if (closed || jumped || !panel.isConnected) return;
    const name = source && viewer()?.nameRect(source);
    // Without its name on screen (a recalled list from another file),
    // a list keeps its place, or opens docked in the reader.
    if (!name || !source) return;
    panel.classList.add("popover");
    const pane = paneOf(code, source.side);
    // A short reader leaves no room to read results under a declaration.
    panel.classList.toggle("short", pane.bottom - pane.top < 360);
    const at = (float: boolean, keep?: Kept) =>
      placeCard(
        panel,
        name,
        pane,
        inkEdge(code, source.side),
        { width: definition ? 260 : 320, wide: definition ? 464 : 768, float },
        keep,
      );
    // Rows wholly inside the list's viewport, or all of them.
    const shown = () => {
      const list = panel.querySelector<HTMLElement>(".results");
      const rows = list?.querySelectorAll("button") ?? [];
      if (!list || !rows.length) return 3;
      const end =
        list.getBoundingClientRect().top +
        list.clientTop +
        list.clientHeight +
        1;
      let count = 0;
      for (const row of rows)
        if (row.getBoundingClientRect().bottom <= end) count++;
      return count === rows.length ? 3 : count;
    };
    // A list that can't show its first result gives up a kept box, then
    // uses the window in a short reader.
    const clipped = () => {
      const list = panel.querySelector<HTMLElement>(".results");
      const first = list?.querySelector("button")?.getBoundingClientRect();
      if (!list || !first) return false;
      return (
        first.bottom >
        list.getBoundingClientRect().top +
          list.clientTop +
          list.clientHeight +
          1
      );
    };
    // Once the code scrolls, a list above or below the name stays on that
    // side instead of flipping as the room on each side changes. It moves
    // only when its first result no longer fits there and does on the
    // other side. A resize places it afresh, inside the smaller window.
    if (resized) kept = undefined;
    const vertical = scrolled && !resized ? side : undefined;
    resized = false;
    let float = false;
    const box = kept ?? vertical;
    kept = at(false, box);
    // Uses can need more room than the card had above or below the name.
    if (!scrolled && kept && kept.arrow !== "left" && !definition) {
      const before = shown();
      if (before < 3) {
        const box = kept;
        kept = at(false);
        if (shown() <= before) kept = at(false, box);
      }
    }
    if (clipped()) {
      kept = at(false);
      if (vertical && clipped()) kept = at(false, box);
    }
    if (!kept && clipped()) {
      float = true;
      kept = at(true);
    }
    const arrow = panel.dataset.arrow;
    side =
      arrow === "up" || arrow === "down"
        ? {
            arrow,
            left: Number.parseFloat(panel.style.left),
            dy: 0,
            width: panel.offsetWidth,
            outside: float,
          }
        : undefined;
    if (kept === vertical) kept = undefined;
  };
  let side: Kept | undefined;
  let scrolled = false;
  let resized = false;
  const schedule = () => {
    if (!frame) frame = requestAnimationFrame(place);
  };
  const scroll = () => {
    scrolled = true;
    schedule();
  };

  // Keep the panel still. Scroll the source so an opened result isn't under
  // it, making room at a file boundary when the code can't scroll farther.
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
      !ink ||
      ink.right <= box.left ||
      ink.left >= box.right ||
      ink.bottom <= box.top ||
      ink.top >= box.bottom
    )
      return;
    const area = surface.getBoundingClientRect();
    // With no room above or below a list that fills a short reader, the
    // list gives up the rows over the destination instead.
    const need = ink.height + 3 * 4;
    const least = 120;
    if (
      Math.max(box.top - area.top, area.bottom - box.bottom) < need &&
      ink.top >= area.top &&
      ink.bottom <= Math.min(area.bottom, innerHeight)
    ) {
      if (box.bottom - ink.bottom - 4 >= least) {
        panel.style.top = `${ink.bottom + 4}px`;
        panel.style.bottom = "";
        panel.style.maxHeight = `${box.bottom - ink.bottom - 4}px`;
        return;
      }
      if (ink.top - 4 - box.top >= least) {
        panel.style.top = `${box.top}px`;
        panel.style.bottom = "";
        panel.style.maxHeight = `${ink.top - 4 - box.top}px`;
        return;
      }
    }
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
  function jump() {
    jumped = true;
    panel.dataset.arrow = "";
    queueMicrotask(() => {
      if (!closed) reveal();
    });
  }
  // Other cursor moves leave the list following its name, unless that puts
  // it over the destination. A list already held still stays so.
  function moved() {
    queueMicrotask(() => {
      if (closed) return;
      if (!jumped) {
        cancelAnimationFrame(frame);
        place();
        const ink = viewer()?.destinationRect();
        const box = panel.getBoundingClientRect();
        if (
          !ink ||
          ink.right <= box.left ||
          ink.left >= box.right ||
          ink.bottom <= box.top ||
          ink.top >= box.bottom
        )
          return;
      }
      jump();
    });
  }
  // A list held still after a jump stays inside the window as it shrinks.
  const contain = () => {
    if (!jumped || !panel.classList.contains("popover")) return;
    const box = panel.getBoundingClientRect();
    const { clientWidth, clientHeight } = document.documentElement;
    const width = Math.min(box.width, clientWidth - 2 * 6);
    const height = Math.min(box.height, clientHeight - 2 * 6);
    const left = Math.max(6, Math.min(box.left, clientWidth - 6 - width));
    const top = Math.max(6, Math.min(box.top, clientHeight - 6 - height));
    if (left === box.left && top === box.top && width === box.width) return;
    if (height < box.height) panel.style.maxHeight = `${height}px`;
    Object.assign(panel.style, {
      left: `${left}px`,
      top: `${top}px`,
      bottom: "",
      width: `${width}px`,
      maxWidth: "",
    });
    reveal();
  };
  place();
  let size = `${surface.clientWidth} ${surface.clientHeight}`;
  const observer = new ResizeObserver(() => {
    schedule();
    const now = `${surface.clientWidth} ${surface.clientHeight}`;
    if (now === size) return;
    size = now;
    resized = true;
    contain();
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
  code.addEventListener("scroll", scroll, true);
  return {
    jump,
    moved,
    destroy() {
      closed = true;
      cancelAnimationFrame(frame);
      observer.disconnect();
      rows.disconnect();
      code.removeEventListener("scroll", scroll, true);
      canvas.style.marginTop = "";
      canvas.style.marginBottom = "";
    },
  };
}
