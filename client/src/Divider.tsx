import { createSignal } from "solid-js";
import { request } from "./api";

function size(key: string, initial: number, min: number, max: number) {
  const [value, set] = createSignal(initial);
  return { key, value, set, initial, min, max };
}

export const panelWidth = size("viewer.panel_width", 0, 200, 2000);
export const listHeight = size("viewer.list_height", 0, 15, 85);
export const splitWidth = size("viewer.split_width", 50, 20, 80);
export const sizes = [panelWidth, listHeight, splitWidth];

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
  const vertical = pane !== listHeight;
  const panel = pane === panelWidth;
  let handle!: HTMLHRElement;
  function save(next: number) {
    if (next === pane.value()) return;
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
    | (ReturnType<typeof measure> & { start: number; next?: number })
    | undefined;
  const coordinate = (e: PointerEvent) => (vertical ? e.clientX : e.clientY);
  function measure() {
    const parent = handle.parentElement;
    if (!parent) throw Error("Missing divider container");
    const box = (
      pane === splitWidth ? (parent.previousElementSibling ?? parent) : parent
    ).getBoundingClientRect();
    const edge = handle.getBoundingClientRect();
    const unit = panel ? 1 : (vertical ? box.width : box.height) / 100;
    const initial = vertical
      ? edge.left + (panel ? edge.width / 2 : 0) - box.left
      : (handle.previousElementSibling?.getBoundingClientRect().height ?? 0);
    let { min, max } = pane;
    if (panel) {
      const fraction = matchMedia("(max-width: 57rem)").matches ? 0.94 : 0.65;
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
  return (
    <hr
      ref={handle}
      class="divider"
      classList={{ panelEdge: panel, listEdge: !vertical }}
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
        drag = { start: coordinate(e), ...measure() };
      }}
      onPointerMove={(e) => {
        if (!drag || !handle.hasPointerCapture(e.pointerId)) return;
        // Move only the guide during a drag. Rewrap the code once on release.
        drag.next = move(drag, coordinate(e) - drag.start);
        const offset =
          drag.next === undefined ? 0 : drag.next * drag.unit - drag.initial;
        handle.style.translate = vertical ? `${offset}px` : `0 ${offset}px`;
      }}
      onPointerUp={(e) => {
        if (handle.hasPointerCapture(e.pointerId) && drag?.next !== undefined)
          save(drag.next);
      }}
      onLostPointerCapture={() => {
        handle.style.translate = "";
        drag = undefined;
      }}
      onDblClick={() => save(pane.initial)}
      onKeyDown={(e) => {
        const keys = vertical
          ? ["ArrowLeft", "ArrowRight"]
          : ["ArrowUp", "ArrowDown"];
        const index = keys.indexOf(e.key);
        if (index < 0) return;
        e.preventDefault();
        e.stopPropagation();
        const bounds = measure();
        const next = move(
          bounds,
          (index ? 1 : -1) * (panel ? 10 : bounds.unit),
        );
        if (next !== undefined) save(next);
      }}
    />
  );
}
