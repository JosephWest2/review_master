import type { Place } from "./navigation";
import { element } from "./viewer/paint";

export interface Drawing {
  // The first line of its source, and how high it was on the page.
  line: number;
  height: number;
  // What the reader chose: the fitted size, the open source and how far the
  // drawing is scrolled sideways.
  fit?: boolean;
  open?: boolean;
  left?: number;
}

// Diagrams that are not drawn again yet. Until then the
// source stays in view in a room as high as the drawing was. A longer source
// scrolls in it.
export const reserved = new WeakMap<Element, Drawing>();

const lineOf = (node: HTMLElement) => Number(node.dataset.lines?.split("-")[0]);

export function drawings(doc: Element): Drawing[] {
  return [...doc.querySelectorAll<HTMLElement>(".md-diagram")].map((figure) => {
    const view = figure.querySelector(".diagram-view");
    return (
      reserved.get(figure) ?? {
        line: lineOf(figure),
        height: figure.getBoundingClientRect().height,
        fit: view?.classList.contains("fit"),
        open: figure.querySelector("details")?.open,
        left: view?.scrollLeft,
      }
    );
  });
}

// Nothing will be drawn, so the source takes its own height. What fills most
// of the pane stays there: the text after the diagram, or else the source.
export function release(pre: HTMLElement) {
  const figure = pre.closest<HTMLElement>(".md-diagram.reserved");
  const doc = figure?.closest(".document");
  if (!figure || !doc) return;
  const view = doc.getBoundingClientRect();
  const room = figure.getBoundingClientRect();
  let last: Element = figure;
  while (!last.nextElementSibling && last.parentElement !== doc)
    last = last.parentElement ?? doc;
  const held =
    (room.bottom < view.top + view.height / 2 && last.nextElementSibling) ||
    pre;
  const { top } = held.getBoundingClientRect();
  // An estimated height would move what is held once it is drawn.
  pre.classList.add("drawn");
  figure.replaceWith(pre);
  // A room that starts in view has text above it, which stays by itself.
  if (room.top < view.top)
    doc.scrollTop += held.getBoundingClientRect().top - top;
}

export function reserve(doc: Element, { drawings }: Place["scrolled"] & {}) {
  const kept = new Map(drawings?.map((drawing) => [drawing.line, drawing]));
  if (!kept.size) return;
  for (const pre of doc.querySelectorAll<HTMLElement>("pre[data-diagram]")) {
    const drawing = kept.get(lineOf(pre));
    if (!drawing) continue;
    const figure = element("figure", "md-diagram reserved");
    figure.dataset.lines = pre.dataset.lines;
    figure.style.height = `${drawing.height}px`;
    reserved.set(figure, drawing);
    pre.replaceWith(figure);
    figure.append(pre);
  }
}
