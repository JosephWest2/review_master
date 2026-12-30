import { createEffect, createRoot, onCleanup, untrack } from "solid-js";
import { behaviour } from "./behaviour";
import { is, pressed, writable } from "./commands";

// Everything that opens over or beside the code registers here with `opens`.
// With several of them open, the keys that close, scroll or step are for the
// active one: what was opened or used last, or what the pointer rested on since.
interface Keys {
  // The part that the keys scroll, as a selector.
  scrolls?: string;
  // Goes to the next place in it, or the previous one.
  step?: (delta: number) => void;
  // Something else that closes before it, as what is inside it does.
  first?: () => HTMLElement | undefined;
  // It can open without the reader asking. The keys that move stay with the code
  // until the reader turns to it.
  unasked?: boolean;
}
interface Thing extends Keys {
  el: HTMLElement;
  close: () => void;
}
type Spot = Thing | "code" | undefined;

// In the order they opened, and in the order the reader last turned to them. The code
// is one of those. It cannot be closed, so the last thing before it is, but the keys
// that move are for the code.
let opened: Thing[] = [];
let used: (Thing | "code")[] = [];
const things = () => used.filter((t) => t !== "code");

// The innermost one. A list can be inside the second pane.
const thingAt = (target: Element) =>
  opened
    .filter(({ el }) => el.contains(target))
    .reduce<Thing | undefined>(
      (a, b) => (a && b.el.contains(a.el) ? a : b),
      undefined,
    );
// The code of either pane is code.
function spotAt(target: Element): Spot {
  const thing = thingAt(target);
  const code = target.closest(".readingSurface");
  return code && (!thing || thing.el.contains(code)) ? "code" : thing;
}

// A list whose name is out of sight comes after everything that shows.
const shown = ({ el }: Thing) => !el.inert && el.checkVisibility();
const last = (some: Thing[]) => some.filter(shown).at(-1) ?? some.at(-1);
function lastToClose(some: Thing[]): Thing | undefined {
  const thing = last(some);
  const before = some.filter(
    (t) =>
      t !== thing &&
      shown(t) &&
      (thing?.el.contains(t.el) || thing?.first?.() === t.el),
  );
  return before.length ? lastToClose(before) : thing;
}

// What a closing key closes. While text is being written, that is what the field
// belongs to, wherever the pointer is.
export function activeThing() {
  const field = document.activeElement;
  const writing = field && writable(field) ? thingAt(field) : undefined;
  const newest = behaviour("viewer.close_first") === "newest";
  return writing ?? lastToClose(newest ? opened : things());
}
// The one of these elements that was active last.
export const lastOf = (els: (HTMLElement | undefined)[]) =>
  things()
    .filter(({ el }) => els.includes(el))
    .at(-1)?.el;

// Only where there is a choice. What opens is on the page a moment later.
let marked: HTMLElement | undefined;
const mark = () => queueMicrotask(remark);
function remark() {
  const next = opened.length > 1 ? activeThing()?.el : undefined;
  if (next === marked) return;
  if (marked) delete marked.dataset.foremost;
  if (next) next.dataset.foremost = "";
  marked = next;
}
// The setting can change while things are open.
createRoot(() =>
  createEffect(() => {
    behaviour("viewer.close_first");
    mark();
  }),
);
function turnTo(spot: Spot) {
  if (!spot) return;
  used = [...used.filter((t) => t !== spot), spot];
  mark();
}

let x = 0;
let y = 0;
// The element under the pointer, and the spot it is part of.
let over: EventTarget | null = null;
let going: Spot;
let timer: ReturnType<typeof setTimeout> | undefined;
// Where the pointer was when something else became active. Until it is moved away,
// what is under it only opened or scrolled there.
let still: { x: number; y: number } | undefined;
const jitter = 4;
function leave() {
  clearTimeout(timer);
  over = null;
  going = undefined;
}
// A pointer that only crosses something is faster than one that arrives there.
function rest() {
  const from = { x, y };
  const ms = behaviour("viewer.rest_ms");
  timer = setTimeout(() => {
    if (Math.hypot(x - from.x, y - from.y) > ms / 4) rest();
    else if (going === "code" || (going && opened.includes(going)))
      turnTo(going);
  }, ms);
}

type Watcher = (target: Element, uses: boolean) => void;
const watchers = new Set<Watcher>();
// Hears where the pointer is, at once, and what the reader uses.
export function watch(watcher: Watcher) {
  watchers.add(watcher);
  onCleanup(() => watchers.delete(watcher));
}

function move(e: PointerEvent) {
  const { target } = e;
  if (!(target instanceof Element)) return;
  for (const tell of watchers) tell(target, false);
  x = e.clientX;
  y = e.clientY;
  // A drag belongs to where it began.
  if (e.buttons || (still && Math.hypot(x - still.x, y - still.y) < jitter))
    return;
  still = undefined;
  if (target === over) return;
  over = target;
  const spot = spotAt(target);
  if (spot === going) return;
  going = spot;
  clearTimeout(timer);
  if (spot) rest();
  // A list can have gone out of sight since.
  mark();
}
// Pressed, scrolled by the wheel or reached with Tab.
function use(target: EventTarget | null) {
  if (!(target instanceof Element)) return;
  for (const tell of watchers) tell(target, true);
  const spot = spotAt(target);
  if (!spot) return;
  leave();
  still = { x, y };
  turnTo(spot);
}
// A touchpad goes on after the fingers left it. Only the start of a turn counts, so
// that a jump or something that opens meanwhile keeps the keys.
let turned: { over?: Spot | Element; at: number } = {
  at: Number.NEGATIVE_INFINITY,
};
function wheel(e: WheelEvent) {
  // With Ctrl it zooms.
  if (e.ctrlKey || !(e.target instanceof Element)) return;
  const last = turned;
  const spot = spotAt(e.target);
  // Each pane has a turn of its own.
  const pane = spot === "code" && e.target.closest(".readingSurface");
  turned = { over: pane || spot, at: e.timeStamp };
  if (turned.over !== last.over || turned.at - last.at > 200) use(e.target);
}
document.addEventListener("pointermove", move, true);
document.addEventListener(
  "pointerdown",
  (e) => {
    stepping = false;
    use(e.target);
  },
  true,
);
document.addEventListener(
  "keydown",
  () => {
    stepping = false;
  },
  true,
);
document.addEventListener("wheel", wheel, { capture: true, passive: true });
document.addEventListener(
  "keyup",
  (e) => e.key === "Tab" && use(document.activeElement),
  true,
);
document.documentElement.addEventListener("pointerleave", leave);
for (const event of ["focusin", "focusout"])
  document.addEventListener(event, mark);

// For the `ref` of an element that opens. It is active at once, and until the
// owner of the `ref` goes.
export function opens(el: HTMLElement, close: () => void, keys: Keys = {}) {
  const thing = { ...keys, el, close };
  opened = [...opened, thing];
  // Whoever opens it does not follow the settings that this reads.
  untrack(() => reopens(el));
  onCleanup(() => {
    opened = opened.filter((t) => t !== thing);
    used = used.filter((t) => t !== thing);
    mark();
  });
}
// Something else was opened in an element that is there already.
export function reopens(el?: HTMLElement) {
  const thing = opened.find((t) => t.el === el);
  if (!thing) return;
  opened = [...opened.filter((t) => t !== thing), thing];
  leave();
  still = { x, y };
  turnTo(thing);
  if (thing.unasked) turnTo("code");
}

// The reader goes to a file or a place in the code. A step in a list leads there too,
// but the next key can be another step.
let stepping = false;
export function reads() {
  if (!stepping) turnTo("code");
}
export function steps() {
  stepping = true;
}

// Whether the active thing takes a key that steps or scrolls.
export function moves(e: KeyboardEvent) {
  const thing = used.at(-1) === "code" ? undefined : last(things());
  const { target } = e;
  if (!thing || !(target instanceof Element)) return false;
  if (target.matches("input,select,textarea")) return false;
  const up = is(e, "pointed_up");
  if (thing.step && (up || is(e, "pointed_down"))) {
    e.preventDefault();
    thing.step(up ? -1 : 1);
    return true;
  }
  const box = thing.scrolls && thing.el.querySelector(thing.scrolls);
  // A few pixels are only rounding.
  if (!box || box.scrollHeight <= box.clientHeight + 4) return false;
  const page = box.clientHeight * 0.9;
  const by = {
    ArrowUp: -40,
    ArrowDown: 40,
    PageUp: -page,
    PageDown: page,
    Home: -box.scrollHeight,
    End: box.scrollHeight,
  }[pressed(e)];
  if (!by) return false;
  // The browser scrolls the part that has the focus.
  if (!box.contains(target)) {
    e.preventDefault();
    box.scrollBy(0, by);
  }
  return true;
}
