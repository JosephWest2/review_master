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

// What a list carries through a change of file or layout.
export interface Pinned {
  docked?: boolean;
  // What has to show after the next jump: a list just opened, a list whose
  // row was followed, or a place Find, a line number or a change went to.
  wants?: "list" | "row" | "place";
}

// The names of the open lists. A new list leaves the others clear.
const names = new Set<() => DOMRect | undefined>();

const overlaps = (a: DOMRect, b: DOMRect) =>
  a.right > b.left && a.left < b.right && a.bottom > b.top && a.top < b.bottom;

// A list at its name is a child of the scroller, so the browser moves it and
// cuts it off with the code. It looks for a place when it opens, when its
// rows arrive and when the pane or layout changes, never on a scroll.
// Docked, it is over the pane's bottom right corner instead. That is for a
// list whose row the reader followed to where its name is out of view.
export function placeNavigation(
  panel: HTMLElement,
  viewer: () => Viewer | undefined,
  source: Source | undefined,
  attached: boolean,
  state: Pinned,
  // The box of a hover card that becomes this list.
  card?: DOMRect,
) {
  const surface = document.querySelector<HTMLElement>(".readingSurface");
  const code = surface?.querySelector<HTMLElement>(".code");
  if (!surface || !code) return;
  if (!source) {
    surface.append(panel);
    return;
  }
  panel.classList.add("popover");
  const { side, excerpt } = source;
  // A name in Peek has no place left once Peek shows something else.
  const peek = attached ? document.querySelector(".peek .excerpt") : null;
  const lost = excerpt && !peek;
  const host = excerpt && peek instanceof HTMLElement ? peek : code;
  const style = panel.style;
  const definition = panel.classList.contains("definitionPanel");
  const line = () =>
    attached && !excerpt ? viewer()?.lineAt(source) : undefined;
  const nameRect = () => {
    if (!attached || lost) return;
    if (!excerpt) return viewer()?.nameRect(source);
    const node = host.querySelector(`[data-line="${source.line}"] > code`);
    if (!node) return;
    const [start, end] = source.columns;
    const range = codeRange(node, node.textContent ?? "", start, end + 1);
    return visibleInk(host, range);
  };
  // Text can be read in the pane's margin too.
  const inView = (ink: DOMRect | undefined, area: HTMLElement) => {
    if (!ink?.width || !area.clientHeight) return;
    const pane = paneOf(area, side);
    return ink.bottom > pane.top - 6 && ink.top < pane.bottom + 6
      ? ink
      : undefined;
  };

  // Moving the panel must not lose its focus or its scroll position.
  function put(parent: HTMLElement) {
    if (panel.parentElement === parent) return;
    if (panel.isConnected && "moveBefore" in parent) {
      parent.moveBefore(panel, null);
      return;
    }
    const top = panel.querySelector(".results")?.scrollTop ?? 0;
    const focus = document.activeElement;
    parent.append(panel);
    panel.querySelector(".results")?.scrollTo(0, top);
    if (focus instanceof HTMLElement && panel.contains(focus))
      focus.focus({ preventScroll: true });
  }

  // How far into the results the first result ends, with its heading,
  // counting at most three lines. A longer one scrolls.
  const first = () => {
    const list = panel.querySelector<HTMLElement>(".results");
    const row = list?.querySelector("button");
    if (!list || !row) return;
    const top = list.getBoundingClientRect().top - list.scrollTop;
    const end = row.getBoundingClientRect().bottom - top;
    const line = Number.parseFloat(getComputedStyle(row).lineHeight);
    return { list, end: line ? Math.min(end, 3 * line) : end };
  };
  // The height of the list's controls and first result.
  const need = () => {
    const max = style.maxHeight;
    style.maxHeight = "none";
    const at = first();
    const height = at ? panel.offsetHeight - at.list.clientHeight + at.end : 0;
    style.maxHeight = max;
    return height && height + 2;
  };
  // A list that can't show its first result doesn't fit where it is.
  const clipped = () => {
    const at = first();
    return !!at && at.list.clientHeight + 1 < at.end;
  };
  // UsageResults caps its height at the configured number of uses,
  // including their file headings, or all the rows for a shorter list.
  const complete = () => {
    const list = panel.querySelector<HTMLElement>(".results");
    return (
      !list ||
      list.clientHeight >=
        (Number.parseFloat(list.style.maxHeight) || list.scrollHeight) - 1
    );
  };
  const inside = (pane: Pane) => {
    const box = panel.getBoundingClientRect();
    return (
      box.left >= pane.left - 1 &&
      box.right <= pane.right + 1 &&
      box.top >= pane.top - 1 &&
      box.bottom <= pane.bottom + 1
    );
  };

  // Only a place the reader went after the list opened is kept clear.
  const went = () => JSON.stringify(viewer()?.destination() ?? null);
  const before = went();
  let going = false;
  const destination = () => {
    going ||= went() !== before;
    const at = going && viewer()?.destination();
    return at ? inView(viewer()?.nameRect(at), code) : undefined;
  };
  const covers = (ink?: DOMRect) =>
    !!ink && overlaps(panel.getBoundingClientRect(), ink);

  // The list's place from its name, tried first at the next placement. A
  // card beside its name, or showing these choices, becomes the list in
  // place. A card above or below only showed what fit there.
  let spot: (Kept & { dx: number }) | undefined;
  const arrow = panel.dataset.arrow;
  const opening = card && nameRect();
  if (
    card &&
    opening &&
    arrow &&
    (arrow === "left" || definition) &&
    !overlaps(card, opening)
  )
    spot = {
      arrow,
      left: card.left,
      dx: card.left - opening.left,
      dy: card.top - opening.top,
      width: card.width,
      fixed: definition && arrow !== "left" ? card.height : undefined,
    };

  // Beside, below or above the name, wherever the most rows show. A strict
  // placement fails rather than cover the reader's destination.
  function atName(name: DOMRect, pane: Pane, strict: boolean) {
    const others = [...names]
      .flatMap((other) => (other === nameRect ? [] : (other() ?? [])))
      .filter((r) => r.width);
    const ink = destination();
    const wide = definition ? 464 : 768;
    const edge = others.length
      ? (_: number, __: number, right: number) =>
          Math.max(right, ...others.map((r) => r.right))
      : inkEdge(host, side);
    const width = definition || others.length ? 260 : 320;
    const at = (keep?: Kept) =>
      placeCard(
        panel,
        name,
        pane,
        edge,
        { width, wide, fullHeight: !definition },
        keep,
      );
    const across = (arrow: string): Kept => {
      const width = Math.min(wide, pane.right - pane.left, innerWidth - 16);
      const left = Math.min(name.left - 32, pane.right - width);
      return { arrow, left: Math.max(pane.left, left), dy: 0, width };
    };
    const fresh = [undefined, across("up"), across("down")];
    const tries = spot
      ? [{ ...spot, left: name.left + spot.dx }, ...fresh]
      : fresh;
    for (const avoid of [[ink, ...others], [ink], ...(strict ? [] : [[]])]) {
      let best: [Kept | undefined] | undefined;
      let most = 0;
      for (const keep of tries) {
        at(keep);
        if (!panel.dataset.arrow || !inside(pane) || clipped()) continue;
        if (avoid.some(covers)) continue;
        if (definition || complete()) return true;
        // Another place has to show at least one more row.
        const list = panel.querySelector(".results");
        const height = list?.clientHeight ?? 0;
        const row = list?.querySelector("button")?.offsetHeight ?? 1;
        if (best && height < most + row) continue;
        most = height;
        best = [keep];
      }
      if (best) {
        at(best[0]);
        return true;
      }
    }
    if (strict) return false;
    // No place shows the first result. Let the pane cut the list off.
    const above = name.top - pane.top;
    const below = pane.bottom - name.bottom;
    at(across(above > below ? "down" : "up"));
    style.maxHeight = `${Math.max(need(), Math.max(above, below) - 8)}px`;
    return true;
  }

  // The list's place in the scrolled content, from the top of its line.
  let fixed:
    | {
        left: number;
        top: number;
        cut: [number, number];
        from: number;
      }
    | undefined;
  // The line's own horizontal scroller, and how far it was scrolled.
  let text: HTMLElement | null | undefined;
  let across = 0;
  // Rows arrived or the pane changed while the name was out of view.
  let stale = false;
  let away = false;
  function release() {
    fixed = undefined;
    stale = false;
    panel.classList.remove("attached");
    Object.assign(style, { height: "", display: "", clipPath: "" });
  }
  function attach(name: DOMRect, strict: boolean) {
    release();
    put(host);
    const pane = paneOf(host, side);
    const edges = [pane.left - 8, pane.right + 8];
    pane.top = Math.min(pane.top, name.top);
    pane.bottom = Math.max(pane.bottom, name.bottom);
    panel.classList.toggle("short", pane.bottom - pane.top < 360);
    if (!atName(name, pane, strict)) return false;
    const box = panel.getBoundingClientRect();
    const view = host.getBoundingClientRect();
    const at = line();
    text = at?.text;
    across = text?.scrollLeft ?? 0;
    spot = {
      arrow: panel.dataset.arrow ?? "",
      left: box.left,
      dx: box.left - name.left,
      dy: box.top - name.top,
      width: box.width,
    };
    fixed = {
      left: box.left - view.left + host.scrollLeft,
      top: box.top - view.top + host.scrollTop - (at?.top ?? 0),
      cut: [edges[0] - box.left, box.right - edges[1]],
      from: across,
    };
    Object.assign(style, {
      left: `${fixed.left}px`,
      width: `${box.width}px`,
      height: `${box.height}px`,
      maxWidth: "none",
      maxHeight: "none",
      bottom: "",
    });
    panel.classList.add("attached");
    state.docked = false;
    follow();
    return true;
  }
  // Wrapped lines above take their measured heights as they are painted.
  function follow() {
    if (!fixed) return;
    const at = line();
    const top = `${fixed.top + (at?.top ?? 0)}px`;
    if (style.top !== top) style.top = top;
    if (!at?.text || at.text === text) return;
    // A line painted again starts at its left edge.
    text = at.text;
    if (across) text.scrollLeft = across;
  }
  // Each line of an unwrapped comparison scrolls sideways on its own. The
  // list is outside the line, so move it and cut it off at the column.
  function slide() {
    if (!fixed || !text) return;
    across = text.scrollLeft;
    const by = across - fixed.from;
    const cut = [fixed.cut[1] - by, fixed.cut[0] + by];
    const [right, left] = cut.map((px) => `${Math.max(-24, px)}px`);
    style.left = `${fixed.left - by}px`;
    style.clipPath = by ? `inset(-24px ${right} -24px ${left})` : "";
  }

  // The pane's bottom right, or its top right if that covers the reader's
  // destination. In a short pane, the larger space beside the destination,
  // and over the toolbar if that is too small for the first result.
  function dock() {
    if (!surface || !code) return;
    release();
    put(surface);
    state.docked = true;
    const pane = paneOf(code, side);
    const tall = pane.bottom - pane.top;
    const width = Math.min(
      pane.right - pane.left,
      definition
        ? 464
        : Math.max(528, Math.min(768, (pane.right - pane.left) * 0.48)),
    );
    const high = !panel.dataset.arrow && style.top === `${pane.top}px`;
    panel.dataset.arrow = "";
    panel.classList.toggle("short", tall < 360);
    const room = (height: number) => {
      style.maxHeight = `${height}px`;
      style.setProperty("--room", style.maxHeight);
    };
    Object.assign(style, {
      left: `${pane.right - width}px`,
      width: `${width}px`,
      maxWidth: "",
      bottom: "",
    });
    const most = definition ? Math.max(208, Math.min(512, tall * 0.46)) : tall;
    const least = need();
    room(Math.max(least, Math.min(tall, most)));
    const ink = destination();
    const low = () => pane.bottom - panel.offsetHeight;
    for (const top of high ? [pane.top, low()] : [low(), pane.top]) {
      style.top = `${top}px`;
      if (!covers(ink)) return;
    }
    if (!ink) return;
    const above = ink.top - 4 - pane.top;
    const below = pane.bottom - ink.bottom - 4;
    const under = below > above && below >= least;
    room(Math.max(least, under ? below : above));
    style.top = `${under ? low() : Math.max(6, ink.top - 4 - panel.offsetHeight)}px`;
  }

  // Whether the list is still whole and right by its name.
  function fits(name: DOMRect) {
    if (!fixed || !spot) return false;
    const box = panel.getBoundingClientRect();
    return (
      Math.abs(box.left - name.left - spot.dx) < 1 &&
      Math.abs(box.top - name.top - spot.dy) < 1 &&
      inside(paneOf(host, side)) &&
      complete()
    );
  }
  function place(fresh = false) {
    const { wants } = state;
    const strict = wants === "row" || !!state.docked;
    // A followed row can still be opening its file.
    if (viewer() || lost) state.wants = undefined;
    const name = inView(nameRect(), host);
    away = !name;
    if (name) {
      const clear = !covers(destination());
      if (fixed && clear && (wants === "place" || fits(name))) return;
      if (fresh) spot = undefined;
      // The next row to try and the place of the last one both have to show.
      if (attach(name, strict || !!panel.querySelector(".chosen"))) return;
    }
    if (name || strict || lost || wants === "list") dock();
    else if (fixed) stale ||= wants !== "place";
    else {
      release();
      put(host);
      style.display = "none";
    }
  }

  // The name coming into view brings back a list that is not beside it.
  function returned() {
    if (fixed && !stale) return;
    const at = line();
    const top = code?.scrollTop ?? 0;
    const near =
      excerpt ||
      (at && at.bottom > top && at.top < top + (code?.clientHeight ?? 0));
    if (!near || !inView(nameRect(), host)) away = true;
    else if (away || stale) place();
  }
  const scrolled = (e: Event) => {
    if (e.target === host) returned();
    else if (e.target === text) slide();
  };
  const painted = () => {
    follow();
    returned();
  };
  const refit = () => place(true);
  const refont = () => queueMicrotask(refit);

  // An unwrapped jump can land on text its line has scrolled out of view.
  const reveal = () => {
    const v = viewer();
    const ink = v?.destinationRect();
    if (!v || !ink || code.classList.contains("wrap")) return;
    const scroller = code.classList.contains("split")
      ? code.querySelector<HTMLElement>(
          `.row.active [data-side=${v.target()?.side}] .source`,
        )
      : code;
    const view = scroller?.getBoundingClientRect();
    if (scroller && view && (ink.left < view.left || ink.right > view.right))
      scroller.scrollLeft +=
        ink.left - view.left - Math.max(0, (view.width - ink.width) / 3);
  };

  const track = surface.querySelector<HTMLElement>(".splitTrack");
  const measure = () =>
    [code, host, track]
      .map((at) => `${at?.className} ${at?.clientWidth} ${at?.offsetHeight}`)
      .join();
  let size = "";
  let observer: ResizeObserver | undefined;
  // Observers run in the order they were made. The viewer's lays out the
  // wrapped lines first.
  function watch() {
    observer?.disconnect();
    size = measure();
    observer = new ResizeObserver(() => {
      // The code is hidden while a file opens.
      if (!code?.clientHeight || size === measure()) return;
      size = measure();
      refit();
    });
    for (const at of [code, host, track]) if (at) observer.observe(at);
  }
  let closed = false;
  names.add(nameRect);
  place();
  watch();
  host.addEventListener("scroll", scrolled, true);
  code.addEventListener("rvw-rows", painted);
  document.addEventListener("rvw-font", refont);
  return {
    place,
    // The viewer has another file or layout, or a jump has landed in it.
    moved(changed: boolean, jump: boolean) {
      queueMicrotask(() => {
        if (closed) return;
        if (changed) {
          fixed = undefined;
          if (viewer()) {
            if (size !== measure()) spot = undefined;
            watch();
          }
        }
        if (jump && state.wants) reveal();
        going ||= jump;
        if (changed || state.wants || state.docked) place();
      });
    },
    destroy() {
      closed = true;
      names.delete(nameRect);
      observer?.disconnect();
      host.removeEventListener("scroll", scrolled, true);
      code.removeEventListener("rvw-rows", painted);
      document.removeEventListener("rvw-font", refont);
    },
  };
}
