import {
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
// Of the open note: the share of the window, and pixels.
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
  // Without a size of its own the note has the one that the style sheet gives it.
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
export function saveSizes(
  changes: { pane: Size; next: number; previous: number }[],
  fail: (e: unknown) => void,
) {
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
      fail(error);
      void loadSizes().catch(fail);
    }
  });
}

export function Divider(props: {
  size: Size;
  label: string;
  fail: (e: unknown) => void;
}) {
  const pane = props.size;
  const second = pane === secondWidth || pane === secondHeight;
  const vertical = pane !== listHeight && pane !== secondHeight;
  const panel = pane === panelWidth;
  let handle!: HTMLHRElement;
  const save = (next: number, previous = pane.value()) =>
    saveSizes([{ pane, next, previous }], props.fail);

  let drag:
    | (ReturnType<typeof measure> & {
        start: number;
        id: number;
        original: number;
        next?: number;
      })
    | undefined;
  let frame = 0;
  function finish(commit = false) {
    if (!drag) return;
    const { next, original, id } = drag;
    drag = undefined;
    cancelAnimationFrame(frame);
    frame = 0;
    window.removeEventListener("keydown", cancelOnEscape, true);
    if (handle.hasPointerCapture(id)) handle.releasePointerCapture(id);
    if (commit && next !== undefined) save(next, original);
    pane.show();
    // ResizeObserver sees the final width after the next frame callbacks.
    frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => {
        frame = 0;
        delete handle.dataset.dragging;
      });
    });
  }
  function cancelOnEscape(e: KeyboardEvent) {
    if (!is(e, "cancel_drag")) return;
    e.preventDefault();
    e.stopPropagation();
    finish();
  }
  onCleanup(() => finish());
  const coordinate = (e: PointerEvent) => (vertical ? e.clientX : e.clientY);
  function nudge(direction: number) {
    if (drag) return;
    const bounds = measure(handle, pane);
    const { initial, unit, sign } = bounds;
    // The keys go from one whole number to the next.
    const to = Math.round(initial / unit + sign * direction * (panel ? 10 : 1));
    const next = move(bounds, to * unit - initial, panel);
    if (next !== undefined) save(next);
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
        panelEdge: panel,
        listEdge: pane === listHeight,
        secondEdge: second,
      }}
      aria-label={props.label}
      aria-orientation={vertical ? "vertical" : "horizontal"}
      aria-valuenow={pane.value()}
      aria-valuemin={pane.initial === 0 ? 0 : pane.min}
      aria-valuemax={pane.max}
      aria-valuetext={
        pane.value() ? `${pane.value()}${panel ? "px" : "%"}` : "Automatic"
      }
      tabindex="0"
      onPointerDown={(e) => {
        if (e.button !== 0 || drag) return;
        handle.setPointerCapture(e.pointerId);
        cancelAnimationFrame(frame);
        frame = 0;
        handle.dataset.dragging = "";
        window.addEventListener("keydown", cancelOnEscape, true);
        drag = {
          id: e.pointerId,
          original: pane.value(),
          start: coordinate(e),
          ...measure(handle, pane),
        };
      }}
      onPointerMove={(e) => {
        if (!drag || !handle.hasPointerCapture(e.pointerId)) return;
        drag.next = move(drag, drag.sign * (coordinate(e) - drag.start), panel);
        frame ||= requestAnimationFrame(() => {
          frame = 0;
          if (drag) pane.show(drag.next ?? drag.original);
        });
      }}
      onPointerUp={(e) => {
        if (handle.hasPointerCapture(e.pointerId)) finish(true);
      }}
      onLostPointerCapture={(e) => {
        if (drag?.id === e.pointerId) finish();
      }}
      onDblClick={() => save(pane.initial)}
      onKeyDown={key}
    />
  );
}

// The size that the divider starts from and its limits here. It grows as the divider goes
// on, or back with the sign -1.
function measure(handle: Element, pane: Size) {
  const parent = handle.parentElement;
  if (!parent) throw Error("Missing divider container");
  const vertical = pane !== listHeight && pane !== secondHeight;
  const second = pane === secondWidth || pane === secondHeight;
  const panel = pane === panelWidth;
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
    return { sign: -1, unit, initial, min, max: pane.max };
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
  return { sign: 1, unit, initial, min, max };
}

// The next size after a drag or a step by that much.
function move(
  { initial, unit, min, max }: ReturnType<typeof measure>,
  delta: number,
  panel: boolean,
) {
  const size = Math.max(min, Math.min(max, (initial + delta) / unit));
  // The styles round a percentage to the pixel, so two decimals are exact.
  const next = panel ? Math.round(size) : Math.round(size * 100) / 100;
  // At a window limit the edge stays, and the limit is not saved.
  const offset = next * unit - initial;
  return offset * Math.sign(delta) > 0.5 ? next : undefined;
}
