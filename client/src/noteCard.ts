import type { Display } from "./Code";

// Whether the card of a note hides the text of the lines that its entry is about, or
// the buttons of the second pane. Undefined if those lines are out of view.
export function hides(card: DOMRect, display?: Display) {
  const over = (box: DOMRect) =>
    box.width > 0 &&
    box.right > card.left &&
    box.left < card.right &&
    box.bottom > card.top + 1 &&
    box.top < card.bottom - 1;
  const head = document.querySelector(".secondHead");
  if (head && over(head.getBoundingClientRect())) return true;
  const ranges = display?.current ? [display.current] : display?.ranges;
  if (!ranges?.length) return false;
  const pane = document.querySelector(
    display?.document ? ".mainPane .document" : ".mainPane .code",
  );
  if (!pane) return;
  const parts = display?.document
    ? [...pane.querySelectorAll<HTMLElement>("[data-lines]")].filter((part) => {
        const [first, last] = (part.dataset.lines ?? "").split("-").map(Number);
        return (
          !part.querySelector("[data-lines]") &&
          ranges.some((r) => first <= r.last && r.first <= last)
        );
      })
    : [
        ...pane.querySelectorAll(
          `${display?.current ? ".currentRange" : ".range"} .source`,
        ),
      ];
  const view = pane.getBoundingClientRect();
  let shown = false;
  for (const part of parts) {
    const { top, bottom, left, right } = part.getBoundingClientRect();
    if (bottom <= view.top || top >= view.bottom) continue;
    shown = true;
    const text = document.createRange();
    text.selectNodeContents(part);
    // Text that does not fit goes on behind the edge of its pane.
    for (const ink of text.getClientRects()) {
      const from = Math.max(ink.left, left);
      const to = Math.min(ink.right, right);
      if (over(new DOMRect(from, ink.top, to - from, ink.height))) return true;
    }
  }
  return shown ? false : undefined;
}
