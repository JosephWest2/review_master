import {
  batch,
  createEffect,
  createSignal,
  onCleanup,
  onMount,
} from "solid-js";
import { control, is } from "./commands";
import { noteHeight, noteWidth, saveSizes } from "./Divider";

// Where a person moved the open note to, in the window. Without it the note is at the
// top right. Each entry has a note of its own, and all of them open there until one is
// collapsed. Without a width of its own it keeps the one it had when it was moved.
export const [notePlace, setNotePlace] = createSignal<{
  x: number;
  y: number;
  width: number;
}>();
export const noteMoved = () => !!notePlace();

const sides = ["n", "s", "e", "w", "ne", "nw", "se", "sw"] as const;
type Side = (typeof sides)[number];
const within = (least: number, n: number, most: number) =>
  Math.max(least, Math.min(n, most));

// Between the bar at the top of the window and the one at its bottom.
export function paneRoom(pane: Element) {
  const { left, top, right, bottom } = (
    pane.closest(".workspace") as HTMLElement
  ).getBoundingClientRect();
  return { left: left + 4, top: top + 4, right: right - 4, bottom: bottom - 4 };
}

// The title bar that moves an open note, and the edges and corners that resize it.
export function NotePane(props: {
  name: string;
  pane: () => HTMLElement;
  // Who moves or resizes the note wants it, also if it opened by itself.
  keep: () => void;
  fail: (error: unknown) => void;
}) {
  let title!: HTMLDivElement;
  // The whole pane stays in the window, also when that gets smaller. In a larger one
  // it is where it was put.
  function fit() {
    const pane = props.pane();
    const at = notePlace();
    if (!at) {
      pane.style.left = pane.style.top = "";
      return;
    }
    const from = (pane.parentElement as HTMLElement).getBoundingClientRect();
    const room = paneRoom(pane);
    pane.style.setProperty("--moved-width", `${at.width}px`);
    const { offsetWidth, offsetHeight } = pane;
    const x = Math.max(room.left, Math.min(at.x, room.right - offsetWidth));
    const y = Math.max(room.top, Math.min(at.y, room.bottom - offsetHeight));
    pane.style.left = `${x - from.left}px`;
    pane.style.top = `${y - from.top}px`;
  }
  onMount(() => {
    const pane = props.pane();
    const slot = pane.parentElement as HTMLElement;
    createEffect(() => {
      pane.classList.toggle("moved", noteMoved());
      fit();
    });
    const resize = new ResizeObserver(fit);
    for (const el of [pane, slot, slot.parentElement as HTMLElement])
      resize.observe(el);
    window.addEventListener("resize", fit);
    onCleanup(() => {
      resize.disconnect();
      window.removeEventListener("resize", fit);
      pane.style.left = pane.style.top = "";
    });
  });

  // What a drag of the title bar or of a side does, until it ends or is taken back.
  interface Act {
    by: (dx: number, dy: number) => void;
    end: (commit: boolean) => void;
  }
  function moving(): Act {
    const pane = props.pane();
    const { left, top, width, height } = pane.getBoundingClientRect();
    const before = notePlace();
    const room = paneRoom(pane);
    return {
      by(dx, dy) {
        setNotePlace({
          x: Math.max(room.left, Math.min(left + dx, room.right - width)),
          y: Math.max(room.top, Math.min(top + dy, room.bottom - height)),
          width: before?.width ?? width,
        });
      },
      end(commit) {
        if (!commit) setNotePlace(before);
      },
    };
  }
  function resizing(side: Side): Act {
    const pane = props.pane();
    const before = notePlace();
    const box = pane.getBoundingClientRect();
    const room = paneRoom(pane);
    const style = getComputedStyle(pane);
    const [north, west] = [side.includes("n"), side.includes("w")];
    const wide = west || side.includes("e");
    const high = north || side.includes("s");
    // At the top right it hangs from its corner, and stays there.
    const home = !before && !north && !side.includes("e");
    const unit = innerHeight / 100;
    const cut = parseFloat(style.maxHeight);
    const least = (title.offsetHeight + 3 * parseFloat(style.fontSize)) / unit;
    const widest = home
      ? parseFloat(style.getPropertyValue("--card-widest"))
      : west
        ? box.right - room.left
        : room.right - box.left;
    const most = home
      ? cardMost(pane)
      : north
        ? box.bottom - room.top
        : room.bottom - box.top;
    const [width, height] = [noteWidth.value(), noteHeight.value()];
    let asked: { width?: number; height?: number } = {};
    return {
      by(dx, dy) {
        asked = {};
        if (wide && dx) {
          const next = Math.round(
            within(
              Math.min(widest, parseFloat(style.minWidth)),
              box.width + (west ? -dx : dx),
              widest,
            ),
          );
          if (Math.abs(next - box.width) > 0.5) asked.width = next;
        }
        if (high && dy) {
          const next = within(
            Math.min(most, Math.max(noteHeight.min, least) * unit),
            box.height + (north ? -dy : dy),
            most,
          );
          if (Math.abs(next - box.height) > 0.5) asked.height = next;
        }
        batch(() => {
          noteWidth.show(asked.width ?? width);
          noteHeight.show(asked.height ? asked.height / unit : height);
        });
        if (home) return;
        // The edge across from it stands still, also where the text ends before the
        // pointer.
        setNotePlace({
          x: west ? box.right - pane.offsetWidth : box.left,
          y: north ? box.bottom - pane.offsetHeight : box.top,
          width: before?.width ?? box.width,
        });
      },
      end(commit) {
        const shown = pane.offsetHeight;
        if (commit) {
          let next = asked.height;
          // The note ends with its text. A pull beyond that is not kept, unless it made
          // one lower that was cut off before.
          const lower = next && box.height > cut - 1 && next < cut;
          if (next && next > shown + 1 && !lower)
            next = cut >= shown ? undefined : shown;
          saveSizes(
            [
              {
                pane: noteWidth,
                next: asked.width ?? width,
                previous: width,
              },
              {
                pane: noteHeight,
                next: next ? Math.round((next / unit) * 100) / 100 : height,
                previous: height,
              },
            ],
            props.fail,
          );
        } else setNotePlace(before);
        batch(() => {
          noteWidth.show();
          noteHeight.show();
        });
      },
    };
  }

  let drag: (Act & { x: number; y: number; id: number }) | undefined;
  let frame = 0;
  let next: [number, number] | undefined;
  function finish(commit = false) {
    if (!drag) return;
    const { end, by } = drag;
    drag = undefined;
    cancelAnimationFrame(frame);
    frame = 0;
    window.removeEventListener("keydown", cancel, true);
    if (commit && next) by(...next);
    if (next) end(commit);
    next = undefined;
  }
  function cancel(e: KeyboardEvent) {
    if (!is(e, "cancel_drag")) return;
    e.preventDefault();
    e.stopPropagation();
    finish();
  }
  onCleanup(() => finish());
  const drags = (act: () => Act) => ({
    onPointerDown(e: PointerEvent & { currentTarget: HTMLElement }) {
      if (e.button !== 0 || drag) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      window.addEventListener("keydown", cancel, true);
      props.keep();
      drag = { ...act(), x: e.clientX, y: e.clientY, id: e.pointerId };
    },
    onPointerMove(e: PointerEvent) {
      if (drag?.id !== e.pointerId) return;
      const by: [number, number] = [e.clientX - drag.x, e.clientY - drag.y];
      // The browser can send one for a click too.
      if (!next && !by[0] && !by[1]) return;
      next = by;
      frame ||= requestAnimationFrame(() => {
        frame = 0;
        if (drag && next) drag.by(...next);
      });
    },
    onPointerUp(e: PointerEvent) {
      if (drag?.id === e.pointerId) finish(true);
    },
    onLostPointerCapture(e: PointerEvent) {
      if (drag?.id === e.pointerId) finish();
    },
  });
  function step(act: Act, dx: number, dy: number) {
    props.keep();
    act.by(dx, dy);
    act.end(true);
  }
  const moves = (dx: number, dy: number) => () => step(moving(), dx, dy);
  const keys = {
    title: control({
      divider_left: moves(-20, 0),
      divider_right: moves(20, 0),
      divider_up: moves(0, -20),
      divider_down: moves(0, 20),
    }),
    w: control({
      divider_left: () => step(resizing("w"), -10, 0),
      divider_right: () => step(resizing("w"), 10, 0),
    }),
    s: control({
      divider_up: () => step(resizing("s"), 0, -innerHeight / 100),
      divider_down: () => step(resizing("s"), 0, innerHeight / 100),
    }),
  };
  const reset = (side: Side) =>
    saveSizes(
      [noteWidth, noteHeight]
        .filter((pane) => (pane === noteWidth ? /[ew]/ : /[ns]/).test(side))
        .map((pane) => ({ pane, next: 0, previous: pane.value() })),
      props.fail,
    );
  return (
    <>
      {/* biome-ignore lint/a11y/useSemanticElements: a fieldset is for a form. */}
      <div
        ref={title}
        class="noteTitle"
        role="group"
        aria-label={`Note of ${props.name}. The arrow keys move it`}
        // biome-ignore lint/a11y/noNoninteractiveTabindex: the arrow keys move it.
        tabindex="0"
        onKeyDown={keys.title}
        {...drags(moving)}
      >
        <span class="cut">{props.name}</span>
      </div>
      {sides.map((side) => {
        const size = side === "w" ? noteWidth : noteHeight;
        const named = side === "w" || side === "s";
        return (
          <hr
            class="noteEdge"
            data-side={side}
            aria-hidden={named ? undefined : "true"}
            aria-label={
              named
                ? `Resize the note ${side === "w" ? "width" : "height"}`
                : undefined
            }
            aria-orientation={side === "w" ? "vertical" : "horizontal"}
            aria-valuenow={size.value()}
            aria-valuemin={0}
            aria-valuemax={size.max}
            aria-valuetext={
              size.value()
                ? `${size.value()}${side === "w" ? "px" : "%"}`
                : "Automatic"
            }
            tabindex={named ? "0" : undefined}
            onKeyDown={(e) => {
              if (side === "w" || side === "s") keys[side](e);
            }}
            onDblClick={() => reset(side)}
            {...drags(() => resizing(side))}
          />
        );
      })}
    </>
  );
}

// How high the note can be where it opens, in pixels.
function cardMost(pane: HTMLElement) {
  pane.style.maxHeight = "var(--card-most)";
  const most = parseFloat(getComputedStyle(pane).maxHeight);
  pane.style.maxHeight = "";
  return most;
}
