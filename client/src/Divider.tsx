import { createSignal, onCleanup } from "solid-js";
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
export const listHeight = size("viewer.list_height", 0, 15, 85);
export const splitWidth = size("viewer.split_width", 50, 20, 80);
// The share of the pane that comes after the divider.
export const secondWidth = size("viewer.second_width", 50, 20, 80);
export const secondHeight = size("viewer.second_height", 40, 20, 80);
export const sizes = [
  panelWidth,
  listHeight,
  splitWidth,
  secondWidth,
  secondHeight,
];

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

export function Divider(props: {
  size: typeof panelWidth;
  label: string;
  fail: (e: unknown) => void;
}) {
  const pane = props.size;
  const second = pane === secondWidth || pane === secondHeight;
  const vertical = pane !== listHeight && pane !== secondHeight;
  // The pane after the divider grows as the divider goes back.
  const sign = second ? -1 : 1;
  const panel = pane === panelWidth;
  let handle!: HTMLHRElement;
  function save(next: number, previous = pane.value()) {
    if (next === previous) return;
    version++;
    pane.set(next);
    writes = writes.then(async () => {
      try {
        await request("change_settings", {
          changes: [
            { key: pane.key, value: next === pane.initial ? undefined : next },
          ],
        });
      } catch (error) {
        props.fail(error);
        void loadSizes().catch(props.fail);
      }
    });
  }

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
  function measure() {
    const parent = handle.parentElement;
    if (!parent) throw Error("Missing divider container");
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
      return { unit, initial, min: pane.min, max: pane.max };
    }
    const initial = vertical
      ? edge.left + (panel ? edge.width / 2 : 0) - box.left
      : (handle.previousElementSibling?.getBoundingClientRect().height ?? 0);
    let { min, max } = pane;
    if (panel) {
      const fraction = compactWindow() ? 0.94 : 0.65;
      max = Math.min(max, Math.floor(box.width * fraction));
    } else if (pane === splitWidth) {
      const floor = parseFloat(
        getComputedStyle(parent).getPropertyValue("--split-min"),
      );
      min = Math.min(50, Math.max(min, Math.ceil(floor / unit)));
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
        min = Math.min(max, Math.max(min, Math.ceil(floor / unit)));
        max = Math.min(
          max,
          Math.floor((initial + Math.min(room, rows)) / unit),
        );
      }
    }
    return { unit, initial, min, max };
  }
  function move(
    { initial, unit, min, max }: ReturnType<typeof measure>,
    delta: number,
  ) {
    const next = Math.max(
      min,
      Math.min(max, Math.round((initial + delta) / unit)),
    );
    // A window limit can put the displayed edge outside the whole-number
    // range. Never snap it back in the opposite direction or save that limit.
    const offset = next * unit - initial;
    return offset * Math.sign(delta) > 0.02 ? next : undefined;
  }
  function nudge(direction: number) {
    if (drag) return;
    const bounds = measure();
    const next = move(bounds, sign * direction * (panel ? 10 : bounds.unit));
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
          ...measure(),
        };
      }}
      onPointerMove={(e) => {
        if (!drag || !handle.hasPointerCapture(e.pointerId)) return;
        drag.next = move(drag, sign * (coordinate(e) - drag.start));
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
