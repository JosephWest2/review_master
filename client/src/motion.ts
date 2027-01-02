import { onCleanup } from "solid-js";

// The person's choice for `viewer.motion`, kept in the browser so that the next
// window starts with it. style.css turns `data-motion` into durations.
const saved = "rvw.motion";
const choices = ["System", "Full", "Reduced", "None"];
const moves = ["translate", "transform", "rotate", "scale"];
const calm = matchMedia("(prefers-reduced-motion: reduce)");
let choice = "System";
let touched = false;
// What the page last moved with. A refresh of the look clears `data-motion`.
let level = "None";

export function show() {
  // What is on screen when a page opens is simply there. Things start to
  // move once somebody points at them or presses a key.
  if (!touched) return;
  const motion =
    choice === "System" ? (calm.matches ? "Reduced" : "Full") : choice;
  document.documentElement.dataset.motion = motion;
  const before = level;
  level = motion;
  if (motion === before || motion === "Full" || before === "None") return;
  // What is on its way arrives, and with Reduced only what moves. A person's
  // stylesheet can animate without end.
  for (const a of document.getAnimations())
    if (
      motion === "Reduced"
        ? a instanceof CSSTransition && moves.includes(a.transitionProperty)
        : a.effect?.getComputedTiming().endTime !== Infinity
    )
      a.finish();
}

// A new scheme or stylesheet is simply there too. Eased, every control would
// trail behind the page. `applyLook` draws them, and `applyMotion` or `show` ends this.
export function holdMotion() {
  delete document.documentElement.dataset.motion;
}

export function applyMotion(next: unknown) {
  if (typeof next !== "string" || !choices.includes(next)) return;
  choice = next;
  show();
  try {
    localStorage.setItem(saved, choice);
  } catch {
    // Storage can be full or refused. The settings arrive soon after.
  }
}

export function startMotion() {
  try {
    applyMotion(localStorage.getItem(saved));
  } catch {
    // Storage this window may not read.
  }
  calm.addEventListener("change", show);
  const start = () => {
    touched = true;
    show();
  };
  for (const type of ["pointermove", "pointerdown", "keydown"])
    addEventListener(type, start, { capture: true, once: true });
}

// Something that closes is gone at once for the page and for the keyboard. Its
// element comes back on top for a moment, inert, to fade where it was. Call this
// just before it is hidden and removed.
export function fadeOut(el: HTMLElement) {
  const parent = el.parentElement;
  const { motion = "None" } = document.documentElement.dataset;
  if (motion === "None" || !parent) return;
  const { left, top, width, height } = el.getBoundingClientRect();
  const { opacity } = getComputedStyle(el);
  const scrolled = [el, ...el.querySelectorAll("*")]
    .filter((part) => part.scrollTop || part.scrollLeft)
    .map((part) => [part, part.scrollLeft, part.scrollTop] as const);
  queueMicrotask(() => {
    el.inert = true;
    // The same window can open again before the copy has gone. Only that one is
    // found by its name or by an id. Styles still match an empty id as `[id]`.
    el.ariaHidden = "true";
    for (const part of el.querySelectorAll("[id]")) part.id = "";
    el.classList.add("leaving");
    Object.assign(el.style, {
      position: "fixed",
      inset: `${top}px auto auto ${left}px`,
      width: `${width}px`,
      height: `${height}px`,
      maxWidth: "none",
      maxHeight: "none",
      margin: "0",
      opacity,
    });
    parent.append(el);
    for (const [part, left, top] of scrolled) part.scrollTo(left, top);
    // A person's stylesheet can animate it without end, so it has 300 ms.
    const ends = el.getAnimations().map((a) => a.finished);
    const limit = el.animate(null, 300).finished;
    Promise.race([Promise.allSettled(ends), limit]).then(() => el.remove());
  });
}

/** A `ref` for an element that fades when the page removes it. */
export const fades = (el: HTMLElement) => onCleanup(() => fadeOut(el));
