import { behaviour } from "./behaviour";
import { closes } from "./commands";
import { element } from "./viewer/paint";

// Middle click scrolls whatever is under it. Chromium offers this only on
// Windows, so the app does it, and cancels the browser's own.

// Moves this small, in pixels, leave the pane still.
const still = 15;
const field = (at: Element) =>
  !!at.closest("input,textarea,select") ||
  (at instanceof HTMLElement && at.isContentEditable);

// A middle click on a scroll bar goes to that place.
function onBar(e: MouseEvent, at: Element) {
  const box = at.getBoundingClientRect();
  return (
    (at.clientWidth > 0 &&
      e.clientX >= box.left + at.clientLeft + at.clientWidth) ||
    (at.clientHeight > 0 &&
      e.clientY >= box.top + at.clientTop + at.clientHeight)
  );
}

// The rows of a comparison move sideways by the pane, not as an element.
const paned = (at: Element) =>
  at.matches(".code") && !!at.parentElement?.querySelector(".overflowing");

// The nearest element that scrolls each way, which can be two elements.
function scrollers(from: Element) {
  let across: Element | undefined;
  let down: Element | undefined;
  for (
    let at: Element | null = from;
    at && !(across && down);
    at = at.parentElement
  ) {
    const { overflowX, overflowY, position } = getComputedStyle(at);
    if (
      paned(at) ||
      (/auto|scroll/.test(overflowX) && at.scrollWidth > at.clientWidth)
    )
      across ??= at;
    if (/auto|scroll/.test(overflowY) && at.scrollHeight > at.clientHeight)
      down ??= at;
    // A list pinned in the code scrolls without moving the code behind it.
    if (down && /absolute|fixed/.test(position)) break;
  }
  return { across, down };
}

// Pixels per second, on the curve Chromium uses at 100%.
const share = () => behaviour("viewer.autoscroll") / 100;
const speed = (distance: number) =>
  Math.abs(distance) < still
    ? 0
    : share() * Math.sign(distance) * 0.008 * Math.abs(distance) ** 2.2;

// Scrolls and says what is left to do. The browser rounds to the pixels of
// the display, which at a low zoom are larger than one here.
function scroll(at: Element, edge: "scrollLeft" | "scrollTop", by: number) {
  const from = at[edge];
  at[edge] = from + by;
  const left = by - (at[edge] - from);
  // More than rounding means that the element is at its end.
  return Math.abs(left) > Math.max(1, 1 / devicePixelRatio) ? 0 : left;
}

let stop: (() => void) | undefined;

function begin(e: PointerEvent, from: Element) {
  const { across, down } = scrollers(from);
  if (!across && !down) return false;
  const start = { x: e.clientX, y: e.clientY };
  let now = start;
  let moved = false;
  let last = performance.now();
  // What each frame leaves to the next.
  let restX = 0;
  let restY = 0;
  const mark = element("div", "autoscroll");
  mark.classList.toggle("across", !!across);
  mark.classList.toggle("down", !!down);
  mark.ariaHidden = "true";
  // The top layer keeps it over an open dialog.
  mark.popover = "manual";
  // Half its size from each edge, so that all of it shows.
  mark.style.left = `clamp(16px, ${start.x}px, 100vw - 16px)`;
  mark.style.top = `clamp(16px, ${start.y}px, 100vh - 16px)`;
  document.body.append(mark);
  mark.showPopover();
  document.documentElement.classList.add("autoscrolling");

  function tick(time: number) {
    if ([across, down].some((at) => at?.isConnected === false)) return stop?.();
    // A frame can start before the click, and a busy page can skip many.
    const seconds = Math.max(0, Math.min(time - last, 100)) / 1000;
    last = time;
    const x = across ? speed(now.x - start.x) * seconds : 0;
    const y = down ? speed(now.y - start.y) * seconds : 0;
    if (down && y) {
      const top = down.scrollTop;
      restY = scroll(down, "scrollTop", restY + y);
      // The browser says so a frame later. By then a fast scroll has passed
      // the rows drawn ahead, and would show an empty pane.
      if (down.scrollTop !== top) down.dispatchEvent(new Event("scroll"));
    }
    // A comparison's pane keeps fractions itself.
    if (across && x && paned(across))
      across.dispatchEvent(
        new WheelEvent("wheel", { deltaX: x, clientX: start.x }),
      );
    else if (across && x) restX = scroll(across, "scrollLeft", restX + x);
    frame = requestAnimationFrame(tick);
  }
  let frame = requestAnimationFrame(tick);

  const controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  stop = () => {
    stop = undefined;
    controller.abort();
    cancelAnimationFrame(frame);
    mark.remove();
    document.documentElement.classList.remove("autoscrolling");
  };
  window.addEventListener(
    "pointermove",
    (e) => {
      now = { x: e.clientX, y: e.clientY };
      moved ||= Math.hypot(now.x - start.x, now.y - start.y) >= still;
    },
    options,
  );
  // Letting go after a drag ends it. Letting go in place does not.
  window.addEventListener("pointerup", () => moved && stop?.(), options);
  window.addEventListener("pointercancel", () => stop?.(), options);
  // Another button during the hold has no pointerdown of its own.
  window.addEventListener(
    "mousedown",
    (e) => e.button !== 1 && stop?.(),
    options,
  );
  // A dialog can open or close without a key or a click.
  window.addEventListener(
    "beforetoggle",
    (e) => e.target instanceof HTMLDialogElement && stop?.(),
    options,
  );
  window.addEventListener("blur", (e) => e.target === window && stop?.(), {
    signal: controller.signal,
  });
  window.addEventListener("wheel", (e) => e.isTrusted && stop?.(), options);
  // The desktop window keeps its zoom keys to itself, and the page only sees
  // that its size changes.
  window.addEventListener("resize", () => stop?.(), options);
  window.addEventListener(
    "keydown",
    (e) => {
      stop?.();
      // The keys that close things close only this.
      if (!closes(e)) return;
      e.preventDefault();
      e.stopImmediatePropagation();
    },
    options,
  );
  return true;
}

// Whether the current press starts or ends scrolling, so that nothing else
// sees any part of it.
let taken = false;
let held = false;
function press(e: Event) {
  if (!(e instanceof MouseEvent) || !(e.target instanceof Element)) return;
  if (!e.isTrusted) return;
  held = e.buttons > 0;
  if (e.type === "pointerdown") {
    taken = !!stop;
    if (stop) stop();
    else if (
      e.button === 1 &&
      share() &&
      e instanceof PointerEvent &&
      !e.target.closest("a[href]") &&
      !field(e.target) &&
      !onBar(e, e.target)
    )
      taken = begin(e, e.target);
  }
  if (taken) e.stopPropagation();
  // Linux pastes into the focused field when the middle button comes up,
  // wherever the pointer is.
  if (
    (taken && !e.type.startsWith("pointer")) ||
    (e.type === "mouseup" && e.button === 1 && !field(e.target))
  )
    e.preventDefault();
}
for (const type of [
  "pointerdown",
  "mousedown",
  "pointerup",
  "mouseup",
  "click",
  "auxclick",
  "contextmenu",
])
  window.addEventListener(type, press, true);
// A key can click a button with no press before it. One during a press
// changes nothing about how that press ends.
window.addEventListener(
  "keydown",
  () => {
    taken &&= held;
  },
  true,
);
