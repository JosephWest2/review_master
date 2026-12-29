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
  // Which diagram it is, and its size, with the part of the height that depends
  // on the width of the window.
  source?: number;
  width?: string;
  canvas?: [number, number];
  view?: number;
}

// Diagrams that are not drawn again yet. Until then the
// source stays in view in a room as high as the drawing was. A longer source
// scrolls in it.
export const reserved = new WeakMap<Element, Drawing>();

function hash(text: string) {
  let sum = 0;
  for (let i = 0; i < text.length; i++)
    sum = (sum * 31 + text.charCodeAt(i)) | 0;
  return sum;
}
const sourceOf = (node: Element) => hash(node.textContent ?? "");

const lineOf = (node: HTMLElement) => Number(node.dataset.lines?.split("-")[0]);

export function drawings(doc: Element): Drawing[] {
  return [...doc.querySelectorAll<HTMLElement>(".md-diagram")].map((figure) => {
    const view = figure.querySelector(".diagram-view");
    const canvas = view?.querySelector("canvas");
    const pre = figure.querySelector("pre");
    return (
      reserved.get(figure) ?? {
        line: lineOf(figure),
        height: figure.getBoundingClientRect().height,
        fit: view?.classList.contains("fit"),
        open: figure.querySelector("details")?.open,
        left: view?.scrollLeft,
        source: pre ? sourceOf(pre) : undefined,
        width: figure.style.getPropertyValue("--drawing-width"),
        canvas: canvas ? [canvas.width, canvas.height] : undefined,
        view: view?.getBoundingClientRect().height,
      }
    );
  });
}

// Nothing will be drawn, so the source takes its own height. What fills most
// of the pane stays there: the text after the diagram, or else the source.
export function release(pre: HTMLElement) {
  // A note need not keep the large room for it. The code would move up into the
  // small one.
  if (pre.dataset.diagram === "tall") delete pre.dataset.diagram;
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
  // The source stays where it is in the page. Moving it would drop its focus and
  // the text selected in it. It is drawn at once, because an estimated height
  // would move what is held, and such a block keeps the margins inside it.
  figure.className = "drawn";
  figure.style.cssText = `margin: ${getComputedStyle(pre).margin}`;
  pre.style.margin = "0";
  // It took the focus as something that scrolls, and that ends now.
  if (document.activeElement === pre) pre.tabIndex = -1;
  // A room that starts in view has text above it, which stays by itself.
  if (room.top < view.top)
    doc.scrollTop += held.getBoundingClientRect().top - top;
}

// What each diagram takes over. The file can have changed: an edited diagram is
// still at its line, but another one can be there while the old one has moved.
export function match(
  drawings: Drawing[],
  now: { line: number; source: number }[],
) {
  const sources = now.map(({ source }) => source);
  const left = new Set(drawings);
  // Each is taken once, and first by the same diagram at the same line.
  const take = (is: (old: Drawing) => boolean) => {
    const found = [...left].find(is);
    if (found) left.delete(found);
    return found;
  };
  const kept = now.map(({ line, source }) =>
    take((old) => old.source === source && old.line === line),
  );
  const moved = now.map(
    ({ source }, i) => kept[i] ?? take((old) => old.source === source),
  );
  return now.map(
    ({ line }, i) =>
      moved[i] ??
      take(
        (old) => old.line === line && !sources.some((s) => s === old.source),
      ),
  );
}

export function reserve(
  doc: Element,
  { drawings = [] }: Place["scrolled"] & {},
) {
  const all = [...doc.querySelectorAll<HTMLElement>("pre[data-diagram]")];
  const kept = match(
    drawings,
    all.map((pre) => ({ line: lineOf(pre), source: sourceOf(pre) })),
  );
  for (const [i, pre] of all.entries()) {
    const drawing = kept[i];
    if (!drawing) continue;
    const figure = element("figure", "md-diagram reserved");
    figure.dataset.lines = pre.dataset.lines;
    pre.replaceWith(figure);
    let { height } = drawing;
    // The window can have another width now, and the drawing another height.
    if (drawing.canvas && drawing.view) {
      figure.style.setProperty("--drawing-width", drawing.width ?? "");
      const view = element("div", `diagram-view${drawing.fit ? " fit" : ""}`);
      const canvas = document.createElement("canvas");
      [canvas.width, canvas.height] = drawing.canvas;
      view.append(canvas);
      figure.append(view);
      height += view.getBoundingClientRect().height - drawing.view;
      view.remove();
    }
    figure.style.height = `${height}px`;
    reserved.set(figure, drawing);
    figure.append(pre);
  }
}
