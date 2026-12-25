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

// Diagrams that are not drawn again yet. Until then, or if that fails, the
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
