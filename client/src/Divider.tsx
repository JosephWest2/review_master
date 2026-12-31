import {
  batch,
  createRenderEffect,
  createRoot,
  createSignal,
  onCleanup,
} from "solid-js";
import { request } from "./api";
import { control, is } from "./commands";
import { compactWindow } from "./look";

function size(key: string, initial: number, min: number, max: number) {
  const [saved, set] = createSignal(initial);
  // A notice for another pane can reload all saved sizes during a drag.
  const [preview, show] = createSignal<number>();
  const value = () => preview() ?? saved();
  return { key, value, set, show, initial, min, max };
}

export const panelWidth = size("viewer.panel_width", 0, 200, 2000);
export const listHeight = size("viewer.list_height", 0, 1, 85);
export const splitWidth = size("viewer.split_width", 50, 20, 80);
// The share of the pane that comes after the divider.
export const secondWidth = size("viewer.second_width", 50, 20, 80);
export const secondHeight = size("viewer.second_height", 40, 20, 80);
// Of the open card of a note: the share of the window, and pixels.
export const noteHeight = size("viewer.note_card_height", 0, 10, 100);
export const noteWidth = size("viewer.note_card_width", 0, 240, 4000);
export const sizes = [
  panelWidth,
  listHeight,
  splitWidth,
  secondWidth,
  secondHeight,
  noteHeight,
  noteWidth,
];

// The sizes are set on the elements that have them, by rules in the layer of the
// settings, so that any rule of the person's own stylesheet wins. A custom
// property would style everything inside them again in each frame of a drag, and with
// it all the code.
const sheet = new CSSStyleSheet();
sheet.replaceSync(`
  @layer look {
    aside {}
    .panelEdge {}
    .reading:not(:has(.items[hidden])) {}
    .splitTrack,
    .code.split ~ .panBars .panBar:first-child,
    .split .cell:first-child,
    .lane[data-side="base"] {}
    .lane[data-side="head"] {}
    .panes[data-place="right"] > .secondPane {}
    .panes[data-place="bottom"] > .secondPane {}
    .noteSlot {}
  }
`);
document.adoptedStyleSheets.splice(-1, 0, sheet);
// Only the values change. A new text for a sheet with a layer styles the whole page.
const [aside, panelEdge, list, left, right, beside, below, slot] = Array.from(
  (sheet.cssRules[0] as CSSLayerBlockRule).cssRules,
  (rule) => (rule as CSSStyleRule).style,
);
createRoot(() => {
  const share = (pane: typeof panelWidth) => `round(${pane.value()}%, 1px)`;
  createRenderEffect(() => {
    const width = panelWidth.value() ? `${panelWidth.value()}px` : "22rem";
    aside.width = `min(${width}, var(--panel-max))`;
    panelEdge.left = aside.width;
  });
  createRenderEffect(() => {
    list.height = listHeight.value() ? share(listHeight) : "";
    list.maxHeight = listHeight.value() ? "none" : "";
  });
  createRenderEffect(() => {
    left.width = `clamp(min(50%, var(--split-min)), ${share(splitWidth)}, 100% - var(--split-min))`;
    right.left = `calc(${left.width} + var(--split-handle))`;
  });
  createRenderEffect(() => {
    beside.width = share(secondWidth);
  });
  createRenderEffect(() => {
    below.height = share(secondHeight);
  });
  // Without a size of its own the card has the one that the style sheet gives it.
  const card = (name: string, size: string, most: string) =>
    slot.setProperty(name, size && `min(${size}, var(${most}))`);
  createRenderEffect(() => {
    const height = noteHeight.value();
    card("--card-height", height ? `${height}vh` : "", "--card-most");
  });
  createRenderEffect(() => {
    const width = noteWidth.value();
    card("--card-width", width ? `${width}px` : "", "--card-widest");
  });
});

let version = 0;
let writes = Promise.resolve();
// A drag or a newer settings notice takes precedence over a pending read.
export function readSizes() {
  const id = ++version;
  return (settings: { key: string; value: unknown }[]) => {
    if (id !== version) return;
    for (const { key, value } of settings) {
      const pane = sizes.find((p) => p.key === key);
      if (pane && typeof value === "number")
        pane.set(value && Math.max(pane.min, value));
    }
  };
}

export async function loadSizes() {
  const apply = readSizes();
  await writes;
  const { settings } = await request<{
    settings: { key: string; value: number }[];
  }>("find_settings", { keys: sizes.map((p) => p.key) });
  apply(settings);
}

type Size = typeof panelWidth;
const flat = [listHeight, secondHeight, noteHeight];
const pixels = [panelWidth, noteWidth];

// `also` is the size on the other axis, for a corner. The edges beside it have the keys.
export function Divider(props: {
  size: Size;
  also?: Size;
  label: string;
  fail: (e: unknown) => void;
}) {
  const pane = props.size;
  const vertical = !flat.includes(pane);
  const second = pane === secondWidth || pane === secondHeight;
  const note = pane === noteWidth || pane === noteHeight;
  let handle!: HTMLHRElement;
  function save(changes: { pane: Size; next: number; previous: number }[]) {
    const made = changes.filter(({ next, previous }) => next !== previous);
    if (!made.length) return;
    version++;
    for (const { pane, next } of made) pane.set(next);
    writes = writes.then(async () => {
      try {
        await request("change_settings", {
          changes: made.map(({ pane: { key, initial }, next }) => ({
            key,
            value: next === initial ? undefined : next,
          })),
        });
      } catch (error) {
        props.fail(error);
        void loadSizes().catch(props.fail);
      }
    });
  }

  interface Axis extends ReturnType<typeof measure> {
    pane: Size;
    start: number;
    original: number;
    next?: number;
  }
  let drag: { id: number; axes: Axis[] } | undefined;
  let frame = 0;
  function finish(commit = false) {
    if (!drag) return;
    const { axes, id } = drag;
    drag = undefined;
    cancelAnimationFrame(frame);
    frame = 0;
    window.removeEventListener("keydown", cancelOnEscape, true);
    if (handle.hasPointerCapture(id)) handle.releasePointerCapture(id);
    if (commit) settle(axes);
    for (const { pane } of axes) pane.show();
    // ResizeObserver sees the final width after the next frame callbacks.
    frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => {
        frame = 0;
        delete handle.dataset.dragging;
      });
    });
  }
  const preview = (axes: Axis[]) =>
    batch(() => {
      for (const { pane, next, original } of axes) pane.show(next ?? original);
    });
  function settle(axes: Axis[]) {
    preview(axes);
    save(
      axes.map(({ pane, next, original, unit, initial, most }) => {
        if (next !== undefined && pane === noteHeight) {
          // The card ends with its text. A pull beyond that is not kept, unless it made
          // a card lower that was cut off before.
          const shown = noteOf(handle).offsetHeight;
          const asked = next * unit;
          const lower = initial > most - 1 && asked < most;
          if (asked > shown + 1 && !lower)
            next =
              most >= shown ? original : Math.ceil((shown / unit) * 100) / 100;
        }
        return { pane, next: next ?? original, previous: original };
      }),
    );
  }
  function cancelOnEscape(e: KeyboardEvent) {
    if (!is(e, "cancel_drag")) return;
    e.preventDefault();
    e.stopPropagation();
    finish();
  }
  onCleanup(() => finish());
  const axis = (pane: Size, start = 0): Axis => ({
    pane,
    start,
    original: pane.value(),
    ...measure(handle, pane),
  });
  const coordinate = (pane: Size, e: PointerEvent) =>
    flat.includes(pane) ? e.clientY : e.clientX;
  function nudge(direction: number) {
    if (drag) return;
    const at = axis(pane);
    const { initial, unit, sign } = at;
    const step = pixels.includes(pane) ? 10 : 1;
    // The keys go from one whole number to the next.
    const to = Math.round(initial / unit + sign * direction * step);
    at.next = move(at, to * unit - initial);
    settle([at]);
    pane.show();
  }
  const back = () => nudge(-1);
  const on = () => nudge(1);
  const key = control(
    vertical
      ? { divider_left: back, divider_right: on }
      : { divider_up: back, divider_down: on },
  );
  return (
    <hr
      ref={handle}
      class="divider"
      classList={{
        panelEdge: pane === panelWidth,
        listEdge: pane === listHeight,
        secondEdge: second,
        noteEdge: note,
        flat: note && !vertical && !props.also,
        corner: !!props.also,
      }}
      aria-hidden={props.also ? "true" : undefined}
      aria-label={props.label}
      aria-orientation={vertical ? "vertical" : "horizontal"}
      aria-valuenow={pane.value()}
      aria-valuemin={pane.initial === 0 ? 0 : pane.min}
      aria-valuemax={pane.max}
      aria-valuetext={
        pane.value()
          ? `${pane.value()}${pixels.includes(pane) ? "px" : "%"}`
          : "Automatic"
      }
      tabindex={props.also ? undefined : "0"}
      onPointerDown={(e) => {
        if (e.button !== 0 || drag) return;
        handle.setPointerCapture(e.pointerId);
        cancelAnimationFrame(frame);
        frame = 0;
        handle.dataset.dragging = "";
        window.addEventListener("keydown", cancelOnEscape, true);
        const panes = props.also ? [pane, props.also] : [pane];
        drag = {
          id: e.pointerId,
          axes: panes.map((pane) => axis(pane, coordinate(pane, e))),
        };
      }}
      onPointerMove={(e) => {
        if (!drag || !handle.hasPointerCapture(e.pointerId)) return;
        for (const at of drag.axes)
          at.next = move(at, at.sign * (coordinate(at.pane, e) - at.start));
        frame ||= requestAnimationFrame(() => {
          frame = 0;
          if (drag) preview(drag.axes);
        });
      }}
      onPointerUp={(e) => {
        if (handle.hasPointerCapture(e.pointerId)) finish(true);
      }}
      onLostPointerCapture={(e) => {
        if (drag?.id === e.pointerId) finish();
      }}
      onDblClick={() =>
        save(
          [pane, props.also]
            .filter((pane) => !!pane)
            .map((pane) => ({
              pane,
              next: pane.initial,
              previous: pane.value(),
            })),
        )
      }
      onKeyDown={key}
    />
  );
}

const noteOf = (handle: Element) =>
  handle.parentElement?.querySelector(".note") as HTMLElement;

// The size that the divider starts from and its limits here. It grows as the divider goes
// on, or back with the sign -1.
function measure(handle: Element, pane: Size) {
  const parent = handle.parentElement;
  if (!parent) throw Error("Missing divider container");
  const vertical = !flat.includes(pane);
  const second = pane === secondWidth || pane === secondHeight;
  const panel = pane === panelWidth;
  if (pane === noteHeight) {
    const card = noteOf(handle);
    const limit = () => parseFloat(getComputedStyle(card).maxHeight);
    const unit = innerHeight / 100;
    const initial = card.offsetHeight;
    const most = limit();
    card.style.maxHeight = "var(--card-most)";
    const max = limit() / unit;
    card.style.maxHeight = "";
    // The bar and a line or two.
    const least = (2 * (parent.parentElement?.clientHeight ?? 0)) / unit;
    const min = Math.min(max, Math.max(pane.min, least));
    return { sign: 1, unit, initial, min, max, most };
  }
  if (pane === noteWidth) {
    const widest = getComputedStyle(parent).getPropertyValue("--card-widest");
    const max = parseFloat(widest);
    const min = Math.min(max, pane.min);
    const initial = parent.offsetWidth;
    return { sign: -1, unit: 1, initial, min, max, most: max };
  }
  const around =
    pane === splitWidth
      ? parent.previousElementSibling
      : second && parent.parentElement;
  const box = (around || parent).getBoundingClientRect();
  const edge = handle.getBoundingClientRect();
  const unit = panel ? 1 : (vertical ? box.width : box.height) / 100;
  if (second) {
    const own = parent.getBoundingClientRect();
    const initial = vertical ? own.width : own.height;
    // Such as "min(204.8px, 67%)", as second.css has it for a pane below.
    const least = getComputedStyle(parent).minHeight;
    const floors = Array.from(least.matchAll(/([\d.]+)(px|%)/g), ([, n, of]) =>
      of === "%" ? Number(n) : Number(n) / unit,
    );
    const floor = floors.length ? Math.min(pane.max, ...floors) : 0;
    const min = Math.max(pane.min, floor);
    return { sign: -1, unit, initial, min, max: pane.max, most: 0 };
  }
  const initial = vertical
    ? panel
      ? (handle.previousElementSibling?.getBoundingClientRect().width ?? 0)
      : edge.left - box.left
    : (handle.previousElementSibling?.getBoundingClientRect().height ?? 0);
  let { min, max } = pane;
  if (panel) {
    const gaps = 3 * parseFloat(getComputedStyle(parent).paddingLeft);
    const room = compactWindow() ? box.width * 0.94 : box.width * 0.65 - gaps;
    max = Math.min(max, Math.floor(room));
  } else if (pane === splitWidth) {
    const floor = parseFloat(
      getComputedStyle(parent).getPropertyValue("--split-min"),
    );
    min = Math.min(50, Math.max(min, floor / unit));
    max = 100 - min;
  } else {
    const list = handle.previousElementSibling;
    const files = parent.querySelector(".files");
    const tree = files?.querySelector(".tree");
    if (list && files && tree) {
      const room =
        files.clientHeight - parseFloat(getComputedStyle(files).flexBasis);
      const rows =
        tree.clientHeight - parseFloat(getComputedStyle(tree).minHeight);
      const floor = parseFloat(getComputedStyle(list).minHeight);
      min = Math.min(max, Math.max(min, floor / unit));
      max = Math.min(max, (initial + Math.min(room, rows)) / unit);
    }
  }
  return { sign: 1, unit, initial, min, max, most: 0 };
}

// The next size after a drag or a step by that much.
function move(
  {
    pane,
    initial,
    unit,
    min,
    max,
  }: ReturnType<typeof measure> & { pane: Size },
  delta: number,
) {
  const size = Math.max(min, Math.min(max, (initial + delta) / unit));
  // The styles round a percentage to the pixel, so two decimals are exact.
  const next = pixels.includes(pane)
    ? Math.round(size)
    : Math.round(size * 100) / 100;
  // At a window limit the edge stays, and the limit is not saved.
  const offset = next * unit - initial;
  return offset * Math.sign(delta) > 0.5 ? next : undefined;
}
