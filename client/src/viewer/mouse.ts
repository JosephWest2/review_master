import { request } from "../api";

export type NameAction = "definition" | "references" | "search";
export const mouseKeys = [
  "viewer.left_click",
  "viewer.middle_click",
  "viewer.right_click",
];
let actions: (NameAction | "none" | undefined)[] = [];
let version = 0;

export async function loadMouse() {
  const id = ++version;
  const { settings } = await request<{
    settings: { key: string; value: NameAction | "none" }[];
  }>("find_settings", { keys: mouseKeys });
  if (id === version)
    actions = mouseKeys.map(
      (key) => settings.find((s) => s.key === key)?.value,
    );
}

function modified(e: MouseEvent) {
  return e.ctrlKey || e.metaKey || e.shiftKey || e.altKey;
}

// On Linux Chromium can paste the primary selection into a focused editor
// after a cancelled auxclick. Cover only the rest of this mouse release.
function preventPrimaryPaste() {
  const cancel = (event: ClipboardEvent) => event.preventDefault();
  document.addEventListener("paste", cancel, { capture: true, once: true });
  setTimeout(() => document.removeEventListener("paste", cancel, true), 0);
}

// A context menu can arrive before or after release. Decide ownership on
// press, but leave the viewer free to select until the gesture is over.
export function nameClicks(
  host: HTMLElement,
  signal: AbortSignal,
  prepare: (
    e: PointerEvent,
    action: NameAction,
  ) => ((up: PointerEvent) => void) | undefined,
) {
  let press: PointerEvent | undefined;
  let run: ReturnType<typeof prepare>;
  const moved = (e: MouseEvent) =>
    press &&
    Math.hypot(e.clientX - press.clientX, e.clientY - press.clientY) > 4;
  host.addEventListener(
    "pointerdown",
    (e) => {
      press = undefined;
      run = undefined;
      const action = actions[e.button];
      if (
        e.pointerType !== "mouse" ||
        modified(e) ||
        !action ||
        action === "none"
      )
        return;
      run = prepare(e, action);
      if (!run) return;
      press = e;
      if (e.button === 1) e.preventDefault();
    },
    { signal },
  );
  host.addEventListener(
    "pointermove",
    (e) => {
      if (run && moved(e)) run = undefined;
    },
    { signal },
  );
  host.addEventListener(
    "pointercancel",
    () => {
      press = run = undefined;
    },
    { signal },
  );
  host.addEventListener(
    "pointerup",
    (e) => {
      const act = run;
      run = undefined;
      // Follow immediately on the first release, without a double-click delay.
      if (
        press?.pointerId === e.pointerId &&
        press.button === e.button &&
        !modified(e) &&
        !moved(e)
      ) {
        if (e.button === 1) preventPrimaryPaste();
        act?.(e);
      }
    },
    { signal },
  );
  for (const type of ["auxclick", "contextmenu"] as const)
    host.addEventListener(
      type,
      (e) => {
        if (press?.button === e.button && !modified(e) && !moved(e))
          e.preventDefault();
      },
      { signal },
    );
  return {
    pending: () => !!run,
    cancel: () => {
      run = undefined;
    },
  };
}

// The name around a UTF-16 offset, if the offset touches one. A name is
// what Whole word treats as one: word characters (as the server's regex
// \w) and `$`. A caret between characters also touches the name that
// ends there.
export function wordAt(text: string, offset: number, caret = false) {
  const name = /[\p{Alphabetic}\p{M}\p{Nd}\p{Pc}\p{Join_Control}$]+/gu;
  for (const match of text.matchAll(name)) {
    const end = match.index + match[0].length;
    if (match.index <= offset && (offset < end || (caret && offset === end)))
      return { word: match[0], index: match.index };
    if (match.index > offset) return;
  }
}
