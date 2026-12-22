import {
  inkEdge,
  type Kept,
  type Pane,
  paneOf,
  placeCard,
  visibleInk,
} from "./popover";
import { codeRange } from "./selection";
import type { Source, Viewer } from "./target";

// Read all anchors and following boxes before moving the first panel.
// Only a change of side, size or visibility needs a fresh placement.
function group() {
  const pins = new Map<
    HTMLElement,
    {
      source?: Source;
      destination: () => Source | undefined;
      name: () => DOMRect | undefined;
      measure: (name: DOMRect | undefined, others: DOMRect[]) => () => void;
    }
  >();
  let frame = 0;
  const batch = { pins, place, schedule, scrolling: false, jumpOnly: false };
  function place(rows?: MutationRecord[]) {
    batch.jumpOnly = false;
    // Docking can reveal a different set of rows. Join its pending frame.
    if (!rows || !frame) flush();
  }
  function flush() {
    cancelAnimationFrame(frame);
    frame = 0;
    const entries = [...pins.values()];
    const names = entries.map((p) => p.name());
    const changes = entries.map((p, i) =>
      p.measure(
        names[i],
        names.filter((n, j): n is DOMRect => j !== i && !!n?.width),
      ),
    );
    batch.scrolling = false;
    for (const apply of changes) apply();
  }
  function schedule(event?: Event) {
    let jump = false;
    const target = event?.target;
    if (target instanceof HTMLElement && target !== event?.currentTarget) {
      const cell = target.closest<HTMLElement>("[data-side]");
      const line = Number(cell?.querySelector(".number")?.textContent);
      const side = cell?.dataset.side;
      const moves = (at?: Source) => at?.line === line && at.side === side;
      const entries = [...pins.values()];
      jump = !entries.some((p) => moves(p.source));
      if (jump && !entries.some((p) => moves(p.destination()))) return;
    }
    // A simultaneous pane scroll or resize still needs the whole group.
    batch.jumpOnly = jump && (!frame || batch.jumpOnly);
    if (event) batch.scrolling = true;
    if (!frame) frame = requestAnimationFrame(flush);
  }
  return batch;
}
const groups = new WeakMap<HTMLElement, ReturnType<typeof group>>();

// A list has two states, chosen afresh at every placement:
// - At its name, while the name is in the pane: beside, above or below it,
//   with an arrow. Above or below, it opens on the side with room and keeps
//   that side while its uses (or first definition) fit there.
// - Docked, while the name is out of the pane or no place at the name
//   leaves the reader's destination clear: the pane's bottom right, or its
//   top right if that covers the destination, without an arrow.
// Either way it stays inside its code pane. The destination is the place
// the last cursor move, Find match or opened result went to.
export function placeNavigation(
  panel: HTMLElement,
  viewer: () => Viewer | undefined,
  source: Source | undefined,
  attached: boolean,
  // The box of a hover card that becomes this list.
  pinned?: DOMRect,
) {
  const surface = panel.parentElement;
  const canvas = surface?.querySelector<HTMLElement>(".canvas");
  const code = canvas?.querySelector<HTMLElement>(".code");
  if (!surface || !canvas || !code) return;
  const excerpt =
    source?.excerpt && attached
      ? surface.closest("main")?.querySelector<HTMLElement>(".peek .excerpt")
      : undefined;
  const nameRect = () => {
    if (!attached) return;
    if (!source?.excerpt) return source && viewer()?.nameRect(source);
    const node = excerpt?.querySelector(`[data-line="${source.line}"] code`);
    if (!node || !excerpt?.isConnected) return;
    const [start, end] = source.columns;
    const range = codeRange(node, node.textContent ?? "", start, end + 1);
    const ink = visibleInk(excerpt, range);
    const box = excerpt.getBoundingClientRect();
    if (ink.bottom > box.top && ink.top < box.top + excerpt.clientHeight)
      return ink;
  };
  let closed = false;
  const batch = groups.get(code) ?? group();
  groups.set(code, batch);
  const { pins, place, schedule } = batch;
  let others: DOMRect[] = [];
  const definition = panel.classList.contains("definitionPanel");
  // A card beside its name, or showing these choices, becomes the list in
  // place. A card above or below only showed what fit there.
  const opening = pinned && nameRect();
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
          fixed: definition && arrow !== "left" ? pinned.height : undefined,
        }
      : undefined;
  let lastX = opening?.left;
  let docked = "";
  // Only a place the reader went after the list opened is kept clear.
  const key = (at?: Source) => JSON.stringify(at ?? null);
  const before = key(viewer()?.destination());
  let going = false;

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
  // How far into the results the first result ends, with its heading,
  // counting at most three lines. A longer one scrolls.
  const first = () => {
    const list = panel.querySelector<HTMLElement>(".results");
    const row = list?.querySelector("button");
    if (!list || !row) return;
    const top = list.getBoundingClientRect().top - list.scrollTop;
    const end = row.getBoundingClientRect().bottom - top;
    const line = Number.parseFloat(getComputedStyle(row).lineHeight);
    return { list, row, end: line ? Math.min(end, 3 * line) : end };
  };
  // UsageResults caps its height at the configured number of uses,
  // including their file headings, or all the rows for a shorter list.
  const wanted = (list: HTMLElement) => Number.parseFloat(list.style.maxHeight);
  // The height of the list's controls and first result.
  const need = () => {
    const max = panel.style.maxHeight;
    panel.style.maxHeight = "none";
    const at = first();
    const height = at ? panel.offsetHeight - at.list.clientHeight + at.end : 0;
    panel.style.maxHeight = max;
    return height && height + 2;
  };
  // A list that can't show its first result doesn't fit where it is.
  const clipped = () => {
    const at = first();
    return !!at && at.list.clientHeight + 1 < at.end;
  };
  // The part of the code view in the window. A name there can be read,
  // even in the pane's margin.
  const visible = () => {
    const view = code.getBoundingClientRect();
    const top = Math.max(view.top, 0);
    const bottom = Math.min(
      view.top + code.clientHeight,
      document.documentElement.clientHeight,
    );
    return (r?: DOMRect) =>
      r && r.bottom > top && r.top < bottom ? r : undefined;
  };
  // Keep the line for scroll filtering, even when its ink is offscreen.
  let target: Source | undefined;
  const spot = () => {
    const went = viewer()?.destination();
    going ||= key(went) !== before;
    target = going ? went : undefined;
    return target && visible()(viewer()?.nameRect(target));
  };
  let ink: DOMRect | undefined;
  const hidden = (box = panel.getBoundingClientRect()) => {
    return (ink && overlaps(box, ink)) || others.some((r) => overlaps(box, r));
  };
  // Follow in the current box while it still fits. Measure before writing
  // anything: re-running placement measures several intermediate widths.
  const follow = (name: DOMRect, pane: Pane, keep: Kept, dx: number) => {
    if (
      !panel.style.left ||
      panel.dataset.arrow !== keep.arrow ||
      outside(pane)
    )
      return false;
    const box = panel.getBoundingClientRect();
    const beside = keep.arrow === "left";
    let above = keep.arrow === "down";
    const left = Math.max(
      pane.left,
      Math.min(keep.left + dx, pane.right - box.width),
    );
    const lowest = pane.bottom - (definition ? 0 : box.height);
    const top = beside
      ? Math.max(pane.top, Math.min(name.top + keep.dy, lowest))
      : name.bottom + 8;
    const upper = name.top - 8 - pane.top;
    const lower = pane.bottom - top;
    let room = above ? upper : lower;
    if (beside && (left <= name.right || room < 200)) return false;
    const at = first();
    // Each result list already reveals the chosen row on resize.
    if (!at) return false;
    const controls = box.height - at.list.clientHeight;
    // A list filling the pane beside its name cannot gain more rows
    // by changing sides. If the pane grows, try the full height again.
    const full = beside && box.height >= pane.bottom - pane.top - 1;
    const rows = definition || full ? at.end + 1 : wanted(at.list);
    let height = box.height;
    if (Math.min(room, height) < controls + rows) {
      if (definition || beside) return false;
      // Above and below have the same width. Compare both heights without
      // laying out the list again. Switch sides only to fit or gain a row.
      const other = above ? lower : upper;
      height = controls + rows;
      if (
        room < height &&
        other >= Math.min(height, room + at.row.offsetHeight)
      ) {
        above = !above;
        room = other;
      }
      if (room < controls + at.end + 1) return false;
    }
    // --room is inherited by every result. Only the declaration uses it
    // here, so leave it alone while the declaration fits at both heights.
    const declaration = panel.querySelector(".usageDeclaration");
    if (declaration) {
      const rem = Number.parseFloat(
        getComputedStyle(document.documentElement).fontSize,
      );
      if (
        declaration.scrollHeight > declaration.clientHeight ||
        room < declaration.scrollHeight + 9 * rem
      )
        return false;
    }
    height = Math.min(room, height);
    if (
      hidden(
        new DOMRect(
          left,
          above ? name.top - 8 - height : top,
          box.width,
          height,
        ),
      )
    )
      return false;
    const tip = beside
      ? (name.top + name.bottom) / 2 - top
      : (name.left + name.right) / 2 - left;
    const limit = beside ? Math.min(room, box.height) : box.width;
    if (tip < 12 || tip > limit - 12) return false;
    const bottom = document.documentElement.clientHeight - name.top + 8;
    return () => {
      const style = panel.style;
      style.setProperty("--tip", `${tip}px`);
      keep.left = left;
      // A full list beside its name can move as one layer. Changing its
      // height on each frame lays out the rows again for no visible gain.
      if (beside && !definition) {
        // The serialized CSS position has less precision than the box.
        const shift = (at: number, css: string) => {
          const delta = at - Number.parseFloat(css);
          return Math.abs(delta) < 0.01 ? 0 : delta;
        };
        style.translate = `${shift(left, style.left)}px ${shift(top, style.top)}px`;
        return;
      }
      if (dx) style.left = `${left}px`;
      if (!beside && above !== (keep.arrow === "down")) {
        panel.dataset.arrow = keep.arrow = above ? "down" : "up";
        style.top = style.bottom = "";
      }
      if (above) style.bottom = `${bottom}px`;
      else style.top = `${top}px`;
      style.maxHeight = `${keep.fixed ?? room}px`;
    };
  };
  const atName = (name: DOMRect, pane: Pane) => {
    const width = definition || others.length ? 260 : 320;
    const wide = definition ? 464 : 768;
    // The space above the name can still win with a jump at its top.
    const at = (keep?: Kept) =>
      placeCard(
        panel,
        name,
        keep?.arrow === "down" &&
          ink &&
          ink.bottom < name.top &&
          ink.right > keep.left &&
          ink.left < keep.left + keep.width
          ? { ...pane, top: Math.max(pane.top, ink.bottom + 4) }
          : pane,
        source?.excerpt
          ? () => Infinity
          : others.length
            ? (_, __, right) => Math.max(right, ...others.map((r) => r.right))
            : inkEdge(code, source?.side ?? "head"),
        {
          width,
          wide,
          fullHeight: !definition,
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
    // The hover's old position can show just one use. Try a fresh
    // placement before settling for a shortened list.
    let best: Kept | undefined;
    let most = 0;
    for (const keep of kept ? [kept, ...tries] : tries) {
      const result = at(keep);
      if (!panel.dataset.arrow || outside(pane) || clipped() || hidden())
        continue;
      const to = panel.dataset.arrow;
      const candidate =
        to === "left" || keep?.fixed
          ? (result ?? keep)
          : { ...across(to), left: Number.parseFloat(panel.style.left) };
      const list =
        !definition && panel.querySelector<HTMLElement>(".usageResults");
      if (!list || list.clientHeight >= wanted(list)) {
        kept = candidate;
        return true;
      }
      // Keep the current side unless moving gains at least a row.
      if (
        !best ||
        list.clientHeight >=
          most + (list.querySelector("button")?.offsetHeight ?? 1)
      ) {
        most = list.clientHeight;
        best = candidate;
      }
    }
    kept = best;
    if (best) at(best);
    return !!best;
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
    // Tall enough for the controls and first result where the pane is.
    const h = definition
      ? Math.min(tall, Math.max(208, tall * 0.46, need()), 512)
      : tall;
    panel.dataset.arrow = "";
    Object.assign(style, { left: `${pane.right - w}px`, width: `${w}px` });
    Object.assign(style, { maxWidth: "", bottom: "" });
    const fill = (top: number, height: number) => {
      style.maxHeight = `${Math.max(0, height)}px`;
      style.setProperty("--room", style.maxHeight);
      style.top = `${top}px`;
    };
    const avoid = [ink, name, ...others].filter(
      (r): r is DOMRect =>
        !!r && r.right > pane.right - w && r.left < pane.right,
    );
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
    if (free()) return avoid;
    put(docked === "top" ? "bottom" : "top");
    if (free()) return avoid;
    const band = freeBand(pane, avoid);
    fill(band[0], Math.min(h, band[1] - band[0]));
    return avoid;
  };

  const freeBand = (pane: Pane, avoid: DOMRect[]) => {
    let band = [pane.top, pane.top];
    let from = pane.top;
    for (const r of [...avoid, new DOMRect(0, pane.bottom + 4, 0, 0)].sort(
      (a, b) => a.top - b.top,
    )) {
      const to = Math.min(r.top - 4, pane.bottom);
      if (to - from > band[1] - band[0]) band = [from, to];
      from = Math.max(from, r.bottom + 4);
    }
    return band;
  };
  const upperEdge = (pane: Pane, avoid: DOMRect[]) =>
    Math.min(
      pane.bottom,
      ...avoid
        .filter((r) => r.bottom > pane.top - 6)
        .map((r) => Math.max(r.top, pane.top - 6) - 4),
    );

  const measure = (name: DOMRect | undefined, rest: DOMRect[]) => {
    others = rest;
    if (!source || !panel.isConnected) return () => {};
    ink = code.clientHeight ? spot() : undefined;
    if (
      batch.jumpOnly &&
      (!ink || !overlaps(panel.getBoundingClientRect(), ink))
    )
      return () => {};
    const pane = paneOf(code, source.side);
    if (excerpt?.isConnected) {
      // Peek spans both columns. Use the space above it for the list.
      const bounds = paneOf(excerpt, source.side);
      Object.assign(pane, bounds, { top: pane.top });
    }
    const shown =
      name?.width && name.bottom > pane.top && name.top < pane.bottom;
    const dx = shown && lastX !== undefined ? name.left - lastX : 0;
    if (shown) lastX = name.left;
    const short = pane.bottom - pane.top < 360;
    if (
      shown &&
      kept &&
      !panel.style.visibility &&
      panel.classList.contains("short") === short
    ) {
      const apply = follow(name, pane, kept, dx);
      if (apply) return apply;
    }
    if (dx) kept = undefined;
    if (!batch.scrolling) return () => layoutPanel(pane, short, name, !!shown);

    // A scroll frame never tries placements. Keep the existing width and
    // dock clear of the moving names. Reconsider on the first idle frame.
    schedule();
    const box = panel.getBoundingClientRect();
    const avoid = [ink, visible()(name), ...others].filter(
      (r): r is DOMRect => !!r && r.right > box.left && r.left < box.right,
    );
    if (!panel.dataset.arrow && !avoid.some((r) => overlaps(box, r)))
      return () => {};
    let [top, end] = freeBand(pane, avoid);
    const at = first();
    if (at && end - top < box.height - at.list.clientHeight + at.end) {
      const edge = upperEdge(pane, avoid);
      if (edge - 6 > end - top) {
        end = edge;
        top = Math.max(6, end - box.height);
      }
    }
    return () => {
      panel.dataset.arrow = "";
      Object.assign(panel.style, {
        translate: "",
        bottom: "",
        left: `${box.left}px`,
        top: `${top}px`,
        maxHeight: `${Math.max(0, end - top)}px`,
      });
    };
  };
  const layoutPanel = (
    pane: Pane,
    short: boolean,
    name: DOMRect | undefined,
    shown: boolean,
  ) => {
    panel.style.translate = "";
    panel.classList.add("popover");
    panel.style.visibility = code.clientHeight ? "" : "hidden";
    if (panel.style.visibility) return;
    panel.classList.toggle("short", short);
    const seen = source?.excerpt ? name : visible()(name);
    const layout = () => {
      if (shown && name && atName(name, pane)) docked = "";
      else return dock(pane, seen);
    };
    const avoid = layout();
    // Only where no place in the pane shows the controls and first result
    // clear of the name and the destination does the list extend above
    // the pane, by as much as they need.
    if (avoid && clipped()) {
      // Extend the same band docking tried, above every name it avoids.
      pane.top = Math.max(
        6,
        Math.min(pane.top, upperEdge(pane, avoid) - need()),
      );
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
  // A cursor move, Find match or opened result is a new destination. The
  // list moves off it.
  const moved = (jump: boolean) => {
    queueMicrotask(() => {
      if (closed) return;
      if (jump) inView();
      else kept = undefined;
      going ||= jump;
      place();
    });
  };
  pins.set(panel, {
    source,
    destination: () => target,
    name: nameRect,
    measure,
  });
  place();
  // A new size places the list afresh.
  let size = "";
  const observer = new ResizeObserver(() => {
    const now = `${code.clientWidth} ${code.clientHeight} ${track?.clientWidth}`;
    if (size && now !== size) kept = undefined;
    size = now;
    schedule();
  });
  observer.observe(surface);
  // The Find bar or a banner changes the pane without resizing the surface.
  observer.observe(code);
  // Moving the split resizes the track without resizing the code area.
  const track = canvas.querySelector(".splitTrack");
  if (track) observer.observe(track);
  // Results and a pending lookup can change the panel's height.
  observer.observe(panel);
  const scrollExcerpt = () => schedule();
  if (excerpt) {
    observer.observe(excerpt);
    excerpt.addEventListener("scroll", scrollExcerpt);
  }
  // Rows arriving can need another place. Place before they are painted.
  const rows = new MutationObserver(place);
  rows.observe(panel, { childList: true, subtree: true });
  code.addEventListener("scroll", schedule, true);
  return {
    moved,
    destroy() {
      closed = true;
      pins.delete(panel);
      schedule();
      excerpt?.removeEventListener("scroll", scrollExcerpt);
      observer.disconnect();
      rows.disconnect();
      if (!pins.size) code.removeEventListener("scroll", schedule, true);
    },
  };
}
