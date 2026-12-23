import { onCleanup } from "solid-js";

// The person's choice for `viewer.motion`, kept in the browser so that the next
// window starts with it. style.css turns `data-motion` into durations.
const saved = "rvw.motion";
const choices = ["System", "Full", "Reduced", "None"];
const calm = matchMedia("(prefers-reduced-motion: reduce)");
let choice = "System";
let touched = false;

function show() {
  // What is on screen when a page opens is simply there. Things start to
  // move once somebody points at them or presses a key.
  if (!touched) return;
  const motion =
    choice === "System" ? (calm.matches ? "Reduced" : "Full") : choice;
  document.documentElement.dataset.motion = motion;
  if (motion !== "None") return;
  // What is on its way arrives. A person's stylesheet can animate without end.
  for (const a of document.getAnimations())
    if (a.effect?.getComputedTiming().endTime !== Infinity) a.finish();
}

// A new scheme or stylesheet is simply there too. Eased, every control would
// trail behind the page. `applyLook` draws them, and `applyMotion` ends this.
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
    .filter((part) => part.scrollTop)
    .map((part) => [part, part.scrollTop] as const);
  queueMicrotask(() => {
    el.inert = true;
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
    for (const [part, top] of scrolled) part.scrollTop = top;
    // A person's stylesheet can animate it without end, so it has 300 ms.
    const ends = el.getAnimations().map((a) => a.finished);
    const limit = el.animate(null, 300).finished;
    Promise.race([Promise.allSettled(ends), limit]).then(() => el.remove());
  });
}

/** A `ref` for an element that fades when the page removes it. */
export const fades = (el: HTMLElement) => onCleanup(() => fadeOut(el));
