import { release, reserved } from "./drawings";
import { element } from "./viewer/paint";

interface Drawing {
  bitmap: ImageBitmap;
  width: number;
  label: string;
  ground: string;
}

// Mermaid uses the document to measure labels and lay out nodes. Share one
// isolated frame, draw one diagram at a time and release it after a quiet spell.
let frame: HTMLIFrameElement | undefined;
let idle: number;
let queue = Promise.resolve();

function discard() {
  frame?.remove();
  frame = undefined;
}

// The ground that the drawing stands on is that of `at`.
function draw(source: string | null, at: Element, signal: AbortSignal) {
  return new Promise<Drawing | null>((resolve) => {
    clearTimeout(idle);
    const { port1, port2 } = new MessageChannel();
    const stop = () => {
      discard();
      finish(null);
    };
    let timer: number;
    function finish(result: Drawing | null) {
      clearTimeout(timer);
      signal.removeEventListener("abort", stop);
      port1.close();
      idle = window.setTimeout(discard, 30_000);
      resolve(result);
    }
    signal.addEventListener("abort", stop, { once: true });
    let ground = "";
    port1.onmessage = ({ data }) => finish(data && { ...data, ground });
    // The sandbox has no same-origin permission, so its origin is opaque.
    // Pass a private reply channel directly to that window.
    const send = (target: HTMLIFrameElement) => {
      if (target !== frame) return;
      // Loading and parsing the bundled library is a one-time cost. Give
      // the first diagram the same time to draw as each subsequent one.
      clearTimeout(timer);
      timer = window.setTimeout(stop, 5000);
      const page = getComputedStyle(at);
      ground = page.backgroundColor;
      const colors = { ground };
      for (const name of ["ink", "strong", "blue", "green", "red", "amber"])
        Object.assign(colors, { [name]: page.getPropertyValue(`--${name}`) });
      const chart = { source, colors };
      target.contentWindow?.postMessage(chart, "*", [port2]);
    };
    if (frame) {
      send(frame);
    } else {
      timer = window.setTimeout(stop, 5000);
      const child = document.createElement("iframe");
      child.sandbox.add("allow-scripts");
      child.setAttribute("aria-hidden", "true");
      child.inert = true;
      child.tabIndex = -1;
      child.className = "diagram-frame";
      child.src = "/diagram.html";
      child.addEventListener("load", () => send(child), { once: true });
      frame = child;
      document.body.append(child);
    }
  });
}

function display(
  pre: HTMLElement,
  { bitmap, width, label, ground }: Drawing,
  signal: AbortSignal,
) {
  const canvas = document.createElement("canvas");
  const surface = canvas.getContext("bitmaprenderer");
  if (!surface) {
    bitmap.close();
    release(pre);
    return;
  }
  canvas.width = bitmap.width;
  canvas.height = bitmap.height;
  surface.transferFromImageBitmap(bitmap);
  // Another colour scheme draws it again, in the same size. Colours can change many
  // times while a person picks one.
  const source = pre.textContent;
  let due = false;
  const redraw = () => {
    if (due) return;
    due = true;
    line(async () => {
      due = false;
      const next = canvas.isConnected && (await draw(source, view, signal));
      if (next) surface.transferFromImageBitmap(next.bitmap);
    });
  };
  document.addEventListener("rvw-look", redraw, { signal });
  canvas.setAttribute("role", "img");
  canvas.setAttribute("aria-label", label || "Mermaid diagram");
  const room = pre.closest<HTMLElement>(".md-diagram.reserved");
  const figure = room ?? element("figure", "md-diagram");
  figure.style.setProperty("--drawing-width", `${width}px`);
  const view = element("div", "diagram-view");
  view.append(canvas);
  figure.dataset.lines = pre.dataset.lines;
  const choice = pre.closest("button");
  if (!room) pre.replaceWith(figure);
  figure.replaceChildren(view);
  // The scheme changed while this one was drawn.
  if (getComputedStyle(view).backgroundColor !== ground) redraw();
  // A response option is already a button. Keep its description passive.
  if (!choice) {
    const fit = document.createElement("button");
    fit.type = "button";
    fit.className = "link";
    const resized = (fitted: boolean) => {
      view.classList.toggle("fit", fitted);
      fit.textContent = fitted ? "Enlarge" : "Fit width";
    };
    fit.addEventListener("click", () =>
      resized(!view.classList.contains("fit")));
    const kept = reserved.get(figure);
    resized(!!kept?.fit);
    const resize = new ResizeObserver(([{ contentRect }]) => {
      fit.hidden = contentRect.width >= width * 0.8;
    });
    resize.observe(view);
    signal.addEventListener("abort", () => resize.disconnect(), { once: true });
    const details = document.createElement("details");
    // Opening the source inside a reading-list note must not fold the note.
    details.addEventListener("click", (event) => event.stopPropagation());
    details.append(element("summary", "", "Diagram source"), pre);
    figure.append(fit, details);
    details.open = !!kept?.open;
    view.scrollLeft = kept?.left ?? 0;
    reserved.delete(figure);
    figure.classList.remove("reserved");
    figure.style.height = "";
  }
}

// One at a time.
function line(run: () => Promise<void>) {
  queue = queue.then(run).catch(() => {});
}

export function diagram(pre: HTMLElement, signal: AbortSignal) {
  const source = pre.textContent;
  if (signal.aborted) return;
  if (!source || source.length > 16_384) return release(pre);
  const observer = new IntersectionObserver(
    ([entry]) => {
      if (!entry.isIntersecting) return;
      observer.disconnect();
      line(async () => {
        if (signal.aborted || !pre.isConnected) return;
        const result = await draw(source, pre, signal);
        if (signal.aborted || !pre.isConnected) result?.bitmap.close();
        else if (!result) release(pre);
        else display(pre, result, signal);
      });
    },
    { rootMargin: "300px" },
  );
  observer.observe(pre);
  signal.addEventListener("abort", () => observer.disconnect(), { once: true });
}
